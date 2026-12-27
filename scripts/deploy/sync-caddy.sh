#!/usr/bin/env bash
# ==============================================================================
#  Garda Inflasi — scripts/deploy/sync-caddy.sh
#  Updates the external Caddy gateway Caddyfile on the VM safely:
#    1. Backs up existing Caddyfile with timestamp.
#    2. Preserves Cloudflare DNS ACME TLS config (CF_API_TOKEN + ACME_EMAIL)
#       and routes PUBLIC_HOST (app.gardainflasi.id) to garda-api:8080 &
#       garda-web:3000 per docker/Caddyfile routing contract.
#    3. Validates syntax via `caddy validate` (auto-restores backup on error).
#    4. Reloads Caddy zero-downtime via `caddy reload`.
#
#  Usage:
#      bash scripts/deploy/sync-caddy.sh [--dry-run]
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../lib/common.sh
source "${SCRIPT_DIR}/../lib/common.sh"
# shellcheck source=../lib/ssh-wrapper.sh
source "${SCRIPT_DIR}/../lib/ssh-wrapper.sh"

install_traps

DRY_RUN="${DRY_RUN:-0}"

usage() {
  sed -n '2,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    -h|--help) usage; exit 0 ;;
    *) die "Opsi tidak dikenal: $1" "Jalankan 'bash scripts/deploy/sync-caddy.sh --help'." ;;
  esac
  shift
done

export DRY_RUN

load_env_deploy
validate_ssh_key

if [[ "$GATEWAY_MODE" != "external" ]]; then
  log_info "GATEWAY_MODE=${GATEWAY_MODE} — melewati sync-caddy eksternal."
  exit 0
fi

CADDYFILE_PATH="${GATEWAY_CADDY_DIR}/caddy/Caddyfile"
TIMESTAMP="$(date -u +%Y%m%d%H%M%S)"

log_section "Sinkronisasi Caddyfile Gateway (${PUBLIC_HOST})"
print_kv "VM"         "${VM_USER}@${VM_HOST}"
print_kv "Caddy dir"  "$GATEWAY_CADDY_DIR"
print_kv "Public"     "$PUBLIC_HOST"
print_kv "Apex"       "${APEX_HOST:-<none>}"
print_kv "Mobile"     "${MOBILE_HOST:-<none>}"

# Build Caddyfile content dynamically in memory.
APEX_BLOCK=""
if [[ -n "${APEX_HOST:-}" && "${APEX_HOST}" != "${PUBLIC_HOST}" ]]; then
  APEX_BLOCK="
http://${APEX_HOST} {
    redir https://${PUBLIC_HOST}{uri} permanent
}

${APEX_HOST} {
    header Strict-Transport-Security \"max-age=63072000; includeSubDomains; preload\"
    redir https://${PUBLIC_HOST}{uri} permanent
}
"
fi

# API aplikasi mobile di host sendiri (MOBILE_HOST di .env.deploy); kosong berarti tidak dipublikasikan.
MOBILE_BLOCK=""
if [[ -n "${MOBILE_HOST:-}" ]]; then
  MOBILE_BLOCK="
http://${MOBILE_HOST} {
    redir https://${MOBILE_HOST}{uri} permanent
}

${MOBILE_HOST} {
    encode gzip zstd

    request_body {
        max_size 10MB
    }

    log {
        output stdout
        format json
    }

    header {
        Strict-Transport-Security \"max-age=63072000; includeSubDomains; preload\"
        X-Content-Type-Options \"nosniff\"
        X-Robots-Tag \"noindex, nofollow, noarchive\"
        -Server
        -Via
        defer
    }

    # X-Forwarded-For ditimpa: API membaca nilai pertama. flush_interval -1 wajib untuk SSE.
    handle /v1/* {
        reverse_proxy garda-api-mobile:8080 {
            flush_interval -1
            header_up X-Forwarded-For {client_ip}
        }
    }

    handle {
        respond 404
    }
}
"
fi

# pgAdmin sengaja tidak dipublikasikan. Buka lewat tunnel SSH:
#   ssh -i secrets/ssh/garda_staging -L 5050:127.0.0.1:5050 ubuntu@VM  lalu http://localhost:5050/pgm/

# Rentang Cloudflare (sama dengan scripts/hardening/garda-firewall.sh, ditambah IPv6).
CF_RANGES="173.245.48.0/20 103.21.244.0/22 103.22.200.0/22 103.31.4.0/22 141.101.64.0/18 108.162.192.0/18 190.93.240.0/20 188.114.96.0/20 197.234.240.0/22 198.41.128.0/17 162.158.0.0/15 104.16.0.0/13 104.24.0.0/14 172.64.0.0/13 131.0.72.0/22 2400:cb00::/32 2606:4700::/32 2803:f800::/32 2405:b500::/32 2405:8100::/32 2a06:98c0::/29 2c0f:f248::/32"

CADDYFILE_CONTENT=$(cat <<EOF
{
    email {\$ACME_EMAIL}
    acme_dns cloudflare {env.CF_API_TOKEN}

    # Secara eksplisit mengaktifkan HTTP/1.1, HTTP/2, dan HTTP/3
    servers {
        protocols h1 h2 h3
        # IP pengunjung asli datang dari Cloudflare; header yang sama dari pihak lain diabaikan.
        trusted_proxies static ${CF_RANGES}
        trusted_proxies_strict
        client_ip_headers CF-Connecting-IP
        strict_sni_host on
        max_header_size 64KB
        # Batas tulis sengaja tidak dipasang: aliran SSE berlangsung lama.
        timeouts {
            read_header 10s
            read_body 60s
            idle 2m
        }
    }
}

# Host yang tidak dikenal dan akses lewat IP: putuskan tanpa jawaban.
http:// {
    abort
}

http://${PUBLIC_HOST} {
    redir https://${PUBLIC_HOST}{uri} permanent
}

${PUBLIC_HOST} {
    encode gzip zstd

    request_body {
        max_size 10MB
    }

    log {
        output stdout
        format json
    }

    header {
        X-Content-Type-Options "nosniff"
        Referrer-Policy "strict-origin-when-cross-origin"
        Permissions-Policy "camera=(self), geolocation=(self), microphone=()"
        Cross-Origin-Opener-Policy "same-origin"
        X-Frame-Options "DENY"
        X-Robots-Tag "noindex, nofollow, noarchive"
        -Server
        -X-Powered-By
        -Via
        defer
    }

    @https protocol https
    header @https Strict-Transport-Security "max-age=63072000; includeSubDomains; preload"

    # Jejak pemindai: berkas tersembunyi, cadangan, skrip yang tidak dipakai aplikasi ini, dan encoding ganda.
    @berkas_terlarang path_regexp (?i)(^|/)\.([^w/]|w[^e]|we[^l])|\.(sql|bak|old|orig|swp|zip|tar|tgz|gz|rar|7z|log|ini|conf|pem|key|php[0-9]?|phtml|phar|asp|aspx|jsp|cgi|pl)(/|\$)|(^|/)(wp-|wordpress|phpmyadmin|cgi-bin|vendor/phpunit)|%(2e|2f|5c|00|25)|\.\.
    # Parameter pengalihan yang menunjuk ke luar situs.
    @alih_keluar expression \`{query}.matches("(?i)(^|&)(next|lanjut|redirect|redirect_uri|return|return_to|returnto|continue|dest)=([a-z][a-z0-9+.-]*(:|%3a)|(/|%2f|%5c|%09)(/|%2f|%5c|%09))")\`

    route {
        handle @berkas_terlarang {
            respond 404
        }

        handle @alih_keluar {
            respond 403
        }

        handle /healthz {
            reverse_proxy garda-api:9090
        }

        handle /api/v2/healthz {
            rewrite * /healthz
            reverse_proxy garda-api:9090
        }

        # Swagger UI / OpenAPI dinonaktifkan di produksi secara bawaan (SEC-13).
        handle /swagger/* {
            respond 404
        }

        # flush_interval -1 wajib untuk SSE (/api/v1/ews/stream & /api/v1/ml/jobs/stream).
        # X-Forwarded-For ditimpa: API membaca nilai pertama, jadi kiriman pengunjung tidak boleh ikut.
        handle /api/v1/* {
            uri strip_prefix /api
            reverse_proxy garda-api:8080 {
                flush_interval -1
                header_up X-Forwarded-For {client_ip}
            }
        }

        # Next.js: BFF Route Handlers (/api/* mempertahankan prefix /api) dan halaman.
        handle {
            reverse_proxy garda-web:3000 {
                header_up X-Forwarded-For {client_ip}
            }
        }
    }
}
${APEX_BLOCK}
${MOBILE_BLOCK}
EOF
)

CADDY_B64="$(printf '%s\n' "$CADDYFILE_CONTENT" | base64 | tr -d '\n')"

REMOTE_CMD=$(cat <<EOF
set -euo pipefail
CADDYFILE="${CADDYFILE_PATH}"
BACKUP="\${CADDYFILE}.bak.${TIMESTAMP}"

if [ -f "\$CADDYFILE" ]; then
  cp "\$CADDYFILE" "\$BACKUP"
fi

printf '%s' "${CADDY_B64}" | base64 -d > "\${CADDYFILE}.tmp"
chmod 644 "\${CADDYFILE}.tmp"
# Write in-place (>) instead of mv so Docker single-file bind mounts keep the same inode inside the container.
cat "\${CADDYFILE}.tmp" > "\$CADDYFILE"
rm -f "\${CADDYFILE}.tmp"

# Heal stale bind-mount inode if a previous tool replaced the file via mv.
if ! docker exec caddy cat /etc/caddy/Caddyfile 2>/dev/null | cmp -s - "\$CADDYFILE"; then
  echo "Bind-mount inode berbeda; me-restart caddy untuk mengaitkan Caddyfile baru..." >&2
  (cd "${GATEWAY_CADDY_DIR}" && docker compose restart caddy)
  sleep 2
fi

if ! docker exec caddy caddy validate --config /etc/caddy/Caddyfile >/dev/null 2>&1; then
  echo "VALIDASI CADDYFILE GAGAL! Mengembalikan backup..." >&2
  docker exec caddy caddy validate --config /etc/caddy/Caddyfile || true
  if [ -f "\$BACKUP" ]; then
    cp "\$BACKUP" "\$CADDYFILE"
  fi
  exit 1
fi

docker exec caddy caddy reload --config /etc/caddy/Caddyfile --force
echo "Caddy reloaded OK (backup: \$BACKUP)"
EOF
)

if [[ "$DRY_RUN" == "1" ]]; then
  echo_cmd "vm_ssh_sudo 'backup + write ${CADDYFILE_PATH} + caddy validate + caddy reload'"
  exit 0
fi

vm_ssh_sudo "$REMOTE_CMD"
log_success "Caddy gateway tersinkronisasi & reloaded untuk https://${PUBLIC_HOST}."
