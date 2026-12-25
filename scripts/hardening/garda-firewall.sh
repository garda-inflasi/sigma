#!/usr/bin/env bash
# Port yang dipublikasikan Docker (80/443) melewati ufw, jadi disaring di rantai DOCKER-USER:
# hanya Cloudflare yang boleh membuka koneksi baru dari luar ke container.
# Terpasang di /usr/local/sbin dan dijalankan garda-firewall.service setiap Docker mulai.
# Daftar IP: https://www.cloudflare.com/ips-v4 (dicek 2026-12-25).
set -euo pipefail

IFACE="${GARDA_IFACE:-eth0}"
CF_V4=(
  173.245.48.0/20 103.21.244.0/22 103.22.200.0/22 103.31.4.0/22 141.101.64.0/18
  108.162.192.0/18 190.93.240.0/20 188.114.96.0/20 197.234.240.0/22 198.41.128.0/17
  162.158.0.0/15 104.16.0.0/13 104.24.0.0/14 172.64.0.0/13 131.0.72.0/22
)

pasang() {
  # Satu transaksi: tidak ada saat rantai kosong atau setengah jadi.
  {
    echo '*filter'
    echo ':DOCKER-USER - [0:0]'
    echo "-A DOCKER-USER -i ${IFACE} -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN"
    for net in "${CF_V4[@]}"; do
      echo "-A DOCKER-USER -i ${IFACE} -s ${net} -p tcp -m conntrack --ctorigdstport 80 -j RETURN"
      echo "-A DOCKER-USER -i ${IFACE} -s ${net} -p tcp -m conntrack --ctorigdstport 443 -j RETURN"
    done
    echo "-A DOCKER-USER -i ${IFACE} -j DROP"
    echo 'COMMIT'
  } | iptables-restore --noflush
  # VM tidak punya IPv6 global; tutup seluruhnya supaya tetap aman bila kelak diaktifkan.
  if ip6tables -S DOCKER-USER >/dev/null 2>&1; then
    printf '*filter\n:DOCKER-USER - [0:0]\n-A DOCKER-USER -i %s -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN\n-A DOCKER-USER -i %s -j DROP\nCOMMIT\n' \
      "$IFACE" "$IFACE" | ip6tables-restore --noflush
  fi
}

lepas() {
  iptables -F DOCKER-USER
  ip6tables -F DOCKER-USER 2>/dev/null || true
}

case "${1:-pasang}" in
  pasang) pasang ;;
  lepas) lepas ;;
  *) echo "pakai: $0 [pasang|lepas]" >&2; exit 2 ;;
esac
