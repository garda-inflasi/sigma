#!/usr/bin/env bash
# ==============================================================================
#  Garda Inflasi — scripts/backup/vm.sh
#  Menjalankan garda_backup.py di VM dari laptop (dipakai target make backup/*).
#
#  Pakai:
#    scripts/backup/vm.sh kunci                 buat pasangan kunci enkripsi di secrets/backup/
#    scripts/backup/vm.sh pasang                salin skrip + sertifikat, pasang timer systemd
#    scripts/backup/vm.sh sekarang              jalankan backup lewat systemd dan ikuti lognya
#    scripts/backup/vm.sh <perintah> [opsi]     daftar | status | verifikasi | pulihkan | kembalikan
# ==============================================================================
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# shellcheck source=../lib/ssh-wrapper.sh
source scripts/lib/ssh-wrapper.sh

KUNCI=secrets/backup/kunci-backup.key
SERTIFIKAT=secrets/backup/penerima-backup.pem

if [[ "${1:-}" == "kunci" ]]; then
  [[ ! -e "$KUNCI" ]] || die "$KUNCI sudah ada. Menggantinya membuat backup lama tidak bisa dibuka."
  mkdir -p secrets/backup && chmod 700 secrets/backup
  (umask 077 && openssl req -x509 -newkey rsa:4096 -sha256 -nodes -days 7300 \
    -subj "/CN=garda-backup" -keyout "$KUNCI" -out "$SERTIFIKAT" 2>/dev/null)
  log_success "Kunci dibuat: $KUNCI"
  log_warn "Simpan salinannya di pengelola kata sandi SEKARANG. Tanpa kunci ini .env dan AES_KEY di backup tidak bisa dibuka."
  exit 0
fi

load_env_deploy
validate_ssh_key
SKRIP="sudo python3 -B '${REMOTE_DIR}/scripts/backup/garda_backup.py'"

case "${1:-}" in
  pasang)
    require_file "$SERTIFIKAT" "Jalankan dulu: make backup/kunci"
    vm_rsync scripts/backup/ "${REMOTE_DIR}/scripts/backup/"
    vm_rsync "$SERTIFIKAT" "${REMOTE_DIR}/penerima-backup.pem"
    vm_ssh "set -e
      for u in garda-backup.service garda-backup.timer garda-backup-cek.service garda-backup-cek.timer; do
        sed 's|@REMOTE_DIR@|${REMOTE_DIR}|g' '${REMOTE_DIR}/scripts/backup/systemd/'\$u | sudo tee /etc/systemd/system/\$u >/dev/null
      done
      sudo systemd-analyze verify /etc/systemd/system/garda-backup.service /etc/systemd/system/garda-backup.timer
      sudo systemctl daemon-reload
      sudo systemctl enable --now garda-backup.timer garda-backup-cek.timer
      systemctl list-timers 'garda-backup*' --no-pager"
    log_success "Timer terpasang. Jalankan backup pertama dengan: make backup/now"
    ;;
  sekarang)
    vm_ssh "sejak=\$(date '+%Y-%m-%d %H:%M:%S'); rc=0
      sudo systemctl start garda-backup.service || rc=\$?
      sudo journalctl -u garda-backup.service --since \"\$sejak\" -o cat --no-pager; exit \$rc"
    ;;
  daftar | status | verifikasi | pulihkan | kembalikan)
    argumen="$(printf ' %q' "$@")"
    if [[ "$1" == pulihkan || "$1" == kembalikan ]] && [[ -t 0 && "${VM_SSH_AUTH_MODE}" == key ]]; then
      # Konfirmasi butuh terminal. nohup tidak dipakai: koneksi putus sebelum penukaran berarti batal.
      opsi=()
      while IFS= read -r baris; do opsi+=("$baris"); done < <(__garda_ssh_opts)
      exec ssh -t "${opsi[@]}" "${VM_USER}@${VM_HOST}" "${SKRIP}${argumen}"
    fi
    vm_ssh "${SKRIP}${argumen}"
    ;;
  *) die "Perintah tidak dikenal: '${1:-}'" "Lihat docs/BACKUP.md." ;;
esac
