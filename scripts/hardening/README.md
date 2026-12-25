# Hardening VM staging

Terpasang 2026-12-25. Berkas di `etc/` adalah salinan yang aktif di VM.

| Berkas | Fungsi |
|---|---|
| `garda-firewall.sh`, `.service` | Port 80/443 container hanya menerima Cloudflare (`DOCKER-USER`; Docker melewati ufw) |
| `etc/ssh/…` | SSH hanya dengan kunci dan hanya `ubuntu`; root ditolak |
| `etc/fail2ban/…` | Blokir IP yang gagal login SSH 5 kali dalam 10 menit |
| `etc/audit/…` | Catat perubahan akun, SSH, cron, layanan, proxy, compose, `.env` |
| `etc/sysctl.d/…`, `etc/apt/…`, `etc/docker/…` | Jaringan kernel, pembaruan keamanan otomatis, rotasi log |

## Masuk ke VM

    ssh -i secrets/ssh/garda_staging ubuntu@43.173.39.71

`secrets/` diabaikan git, rsync, dan Docker. Simpan cadangan kunci di pengelola kata sandi: tanpa kunci, jalan masuk hanya konsol cloud.

pgAdmin: tambahkan `-L 5050:127.0.0.1:5050`, lalu buka http://localhost:5050/pgm/.

## Pemeriksaan

    sudo ufw status verbose; sudo iptables -S DOCKER-USER
    sudo fail2ban-client status sshd
    sudo ausearch -k proxy -k deploy -k ssh -ts today -i

## Content-Security-Policy

CSP halaman dibuat per permintaan di `apps/web/src/middleware.ts` (`src/lib/keamanan/csp.ts`): skrip hanya dari origin sendiri atau dengan nonce, tanpa `unsafe-inline` maupun `unsafe-eval` (eval hanya untuk `next dev`).

Risiko yang diterima: `style-src` masih `'unsafe-inline'`, karena Leaflet, Recharts, dan Motion menulis atribut `style` yang tidak bisa diberi nonce. Gaya tidak dapat menjalankan skrip.

Cloudflare Web Analytics sengaja tetap terblokir. Matikan di dasbor Cloudflare, jangan beri pengecualian.

## Membatalkan

Konfigurasi awal ada di `/root/cadangan-hardening/` pada VM.

    sudo ufw disable; sudo garda-firewall lepas
    sudo rm /etc/ssh/sshd_config.d/00-garda-hardening.conf && sudo sshd -t && sudo systemctl reload ssh

Bila Cloudflare menambah rentang IP, perbarui daftar di `garda-firewall.sh` dan `scripts/deploy/sync-caddy.sh`.
