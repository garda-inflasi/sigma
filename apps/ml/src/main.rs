//! Thin composition root & CLI entrypoint for `apps/mlv2`.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;

use clap::{Parser, Subcommand};
use ml::config::MlConfig;
use ml::ops::{ReadinessState, run_healthcheck, serve_ops};
use ml::{control, evaluasi, inference, telemetry, worker};
use tokio::sync::oneshot;

#[derive(Debug, Parser)]
#[command(name = "mlv2", version = ml_domain::VERSION, about = "Garda Inflasi ML v2 (Rust)")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Jalankan HTTP inference & simulasi API (:8000) + ops server (:9093).
    Inference,
    /// Jalankan HTTP control plane (:8092) + ops server (:9093).
    Control,
    /// Jalankan worker penjadwal siklus ML (tiap 1 jam) + ops server (:9093).
    Worker {
        /// Mode eksekusi eksplisit (`live` atau `shadow`). Tidak pernah diam-diam ke shadow.
        #[arg(long, value_enum, default_value_t = worker::RunMode::Live)]
        mode: worker::RunMode,
        /// Jalankan tepat satu putaran siklus lalu keluar.
        #[arg(long)]
        once: bool,
        /// Seed dataset shadow Parquet ke prefix terisolasi (hanya sah dengan `--mode shadow`).
        #[arg(long)]
        seed_shadow: bool,
        /// Prefix S3 terisolasi untuk shadow run (mis. `_shadow/mlv2`).
        #[arg(long)]
        shadow_prefix: Option<String>,
        /// Key S3 Parquet raw input eksplisit.
        #[arg(long)]
        raw_key: Option<String>,
    },
    /// Laporkan (atau hapus dengan `--apply`) baris sintetis `run_origin = 'shadow'`.
    CleanupSynthetic {
        /// Mode dry-run (default aman; tidak menghapus baris apa pun).
        #[arg(long, default_value_t = true)]
        dry_run: bool,
        /// Terapkan penghapusan nyata hanya untuk `is_synthetic = true AND run_origin = 'shadow'`.
        #[arg(long)]
        apply: bool,
    },
    /// Bandingkan varian model sepanjang riwayat, termasuk jendela hari besar (hanya membaca, kecuali `--simpan`).
    Evaluasi {
        /// Hari riwayat yang dibaca.
        #[arg(long, default_value_t = 1100)]
        riwayat_hari: i64,
        /// Titik asal pertama yang dinilai.
        #[arg(long, default_value = "2024-12-01")]
        mulai: chrono::NaiveDate,
        /// Awalan nama varian yang dijalankan (dipisah koma); kosong berarti semua.
        #[arg(long, value_delimiter = ',')]
        varian: Vec<String>,
        /// Nilai prediksi seperti yang terbit, dibanding harga terakhir, bukan varian.
        #[arg(long, conflicts_with = "varian")]
        terbit: bool,
        /// Jumlah hari audit kebocoran: pipeline asli dijalankan pada data yang dipotong di hari itu.
        #[arg(long, default_value_t = 0, requires = "terbit")]
        audit: usize,
        /// Simpan hasil `--terbit` ke PostgreSQL untuk tab Evaluasi.
        #[arg(long, requires = "terbit")]
        simpan: bool,
    },
    /// Periksa `/readyz` pada ops port lokal (untuk Docker/K8s HEALTHCHECK).
    Healthcheck {
        /// Alamat ops port target (bawaan dari `ML_OPS_ADDR` atau `127.0.0.1:9093`).
        #[arg(long)]
        addr: Option<SocketAddr>,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let cfg = match MlConfig::from_process_env() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("konfigurasi mlv2 tidak valid: {err}");
            std::process::exit(1);
        }
    };

    let cmd = cli.command.unwrap_or(Command::Inference);
    if let Command::Healthcheck { addr } = cmd {
        let target = addr.unwrap_or(cfg.ops_addr);
        if let Err(err) = run_healthcheck(target).await {
            eprintln!("healthcheck gagal: {err}");
            std::process::exit(1);
        }
        return;
    }

    if let Command::Evaluasi { riwayat_hari, mulai, varian, terbit, audit, simpan } = cmd {
        let args = evaluasi::EvalArgs { history_days: riwayat_hari, mulai, varian, terbit, audit, simpan };
        match evaluasi::run(&cfg, args).await {
            Ok(hasil) => println!("{}", serde_json::to_string_pretty(&hasil).unwrap_or_default()),
            Err(err) => {
                eprintln!("evaluasi gagal: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Command::CleanupSynthetic { dry_run, apply } = cmd {
        let do_apply = apply;
        let _ = dry_run;
        match worker::cleanup_synthetic(&cfg, do_apply).await {
            Ok(report) => {
                println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
                return;
            }
            Err(err) => {
                eprintln!("cleanup-synthetic gagal: {err}");
                std::process::exit(1);
            }
        }
    }

    telemetry::init_tracing();
    let metrics = telemetry::init_metrics().ok();

    let (mode, require_infra) = match &cmd {
        Command::Inference => ("inference", false),
        Command::Control => ("control", false),
        Command::Worker { .. } => ("worker", false),
        Command::Healthcheck { .. } | Command::CleanupSynthetic { .. } | Command::Evaluasi { .. } => unreachable!(),
    };

    let readiness = ReadinessState::new(mode, require_infra);
    let (ops_shutdown_tx, ops_shutdown_rx) = oneshot::channel::<()>();
    let ops_addr = cfg.ops_addr;
    let ops_readiness = readiness.clone();
    let ops_task = tokio::spawn(async move {
        let _ = serve_ops(ops_addr, ops_readiness, metrics, async move {
            let _ = ops_shutdown_rx.await;
        })
        .await;
    });

    let result = match cmd {
        Command::Inference => inference::run_inference_server(&cfg).await,
        Command::Control => control::run_control_server(&cfg).await,
        Command::Worker {
            mode,
            once,
            seed_shadow,
            shadow_prefix,
            raw_key,
        } => {
            if let Err(err) = worker::validate_worker_mode(mode, seed_shadow, shadow_prefix.as_deref()) {
                Err(err)
            } else {
                worker::run_worker(
                    &cfg,
                    worker::WorkerOptions {
                        mode,
                        once,
                        seed_shadow,
                        shadow_prefix,
                        raw_key,
                        only_new_prices: false,
                    },
                )
                .await
            }
        }
        Command::Healthcheck { .. } | Command::CleanupSynthetic { .. } | Command::Evaluasi { .. } => unreachable!(),
    };

    readiness.shutting_down.store(true, Ordering::Release);
    let _ = ops_shutdown_tx.send(());
    let _ = ops_task.await;

    if let Err(err) = result {
        tracing::error!(error = %err, "mlv2 berhenti dengan galat");
        std::process::exit(1);
    }
}
