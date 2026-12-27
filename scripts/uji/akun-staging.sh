#!/usr/bin/env bash
# Akun uji aplikasi lapangan di staging: dua petugas, satu koordinator, satu validator, semuanya di Banda Aceh (1171).
#
#   scripts/uji/akun-staging.sh naik     buat atau aktifkan lagi; sandi acak baru setiap kali
#   scripts/uji/akun-staging.sh turun    nonaktifkan akunnya dan cabut semua sesinya (datanya tetap)
#
# Sandi ditulis ke secrets/akun-uji-staging.txt (tidak masuk git), tidak ke layar. Server tujuan dari .env.deploy, dan harus
# DEPLOY_ENV=staging. Harga dari akun ini masuk ke validasi seperti harga biasa: tolak setelah selesai menguji.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
aksi=${1:-}
[[ "$aksi" == naik || "$aksi" == turun ]] || { sed -n '2,8p' "$0" >&2; exit 2; }
set -a
# shellcheck source=/dev/null
source .env.deploy
set +a
KELUARAN=secrets/akun-uji-staging.txt
AKUN=(petugas1:OPS_MAHASISWA petugas2:OPS_MAHASISWA koordinator:MANAJER_PROGRAM validator:OPS_KOORDINATOR)

vm() { # vm <perintah>: SQL atau skrip dari stdin
  ssh -i "${SSH_KEY_PATH/#\~/$HOME}" -p "$SSH_PORT" -o BatchMode=yes -o ConnectTimeout=10 "$VM_USER@$VM_HOST" "$1"
}
psql_vm() {
  vm "docker exec -i garda-postgres sh -c 'psql -q -At -v ON_ERROR_STOP=1 -U \"\$POSTGRES_USER\" -d \"\$POSTGRES_DB\"'"
}

vm "grep -qx 'DEPLOY_ENV=staging' '$REMOTE_DIR/.env'" </dev/null || { echo "Server ini bukan staging; dibatalkan." >&2; exit 1; }

if [[ "$aksi" == turun ]]; then
  psql_vm <<'SQL'
BEGIN;
UPDATE refresh_tokens SET revoked_at = NOW()
 WHERE revoked_at IS NULL AND user_id IN (SELECT id FROM pengguna WHERE email LIKE 'uji.%@gardainflasi.id');
UPDATE pengguna SET status = 'NONAKTIF', password_hash = NULL WHERE email LIKE 'uji.%@gardainflasi.id';
COMMIT;
SQL
  echo "Akun uji dinonaktifkan dan sesinya dicabut."
  exit
fi

umask 077
mkdir -p secrets
sql="BEGIN;"
isi=""
for a in "${AKUN[@]}"; do
  nama=${a%%:*} peran=${a#*:} email="uji.${a%%:*}@gardainflasi.id" sandi="Uji-$(openssl rand -hex 10)"
  isi+="$email $sandi $peran"$'\n'
  sql+="
INSERT INTO pengguna (nama, email, password_hash, peran, lapis, lembaga, kabupaten_kode, status)
VALUES ('Uji $nama', '$email', crypt('$sandi', gen_salt('bf', 12)), '$peran', 'OPERASIONAL', 'Uji staging', '1171', 'AKTIF')
ON CONFLICT (email) DO UPDATE SET password_hash = EXCLUDED.password_hash, status = 'AKTIF', peran = EXCLUDED.peran;"
done
psql_vm <<<"$sql
COMMIT;"
printf '%s' "$isi" >"$KELUARAN"
echo "Empat akun uji siap; email dan sandinya di $KELUARAN"
