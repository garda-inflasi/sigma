SHELL := /bin/bash

.PHONY: help setup/env dev/api dev/web build/api build/web build/gardactl test/api test/ml test/web test/e2e lint/api lint/web gen-module db/migrate db/migrate/down db/migrate/version db/seed/reference db/seed/admin db/seed/demo db/impor/kecamatan ctl/ingest ctl/kpi openapi/sync openapi/check db/backup db/restore db/backup/verify backup/kunci backup/pasang backup/now backup/list backup/status backup/verify backup/restore backup/undo backup/uji docker/backup/up docker/up docker/down docker/infra/up docker/infra/down docker/app/up docker/app/down docker/demo/up docker/demo/down clean deploy deploy/sync deploy/build deploy/save deploy/transfer deploy/init-env deploy/init-vm deploy/sync-caddy deploy/remote deploy/uji deploy/prune rollback status logs mongo/tunnel

# Muat konfigurasi root `.env` ke environment semua target (backend, db, dsb).
# File dibuat dari `make setup/env`. Abaikan error bila belum ada.
-include .env
export

help: ## Show this help
	@grep -E '^[a-zA-Z/_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-20s\033[0m %s\n", $$1, $$2}'

setup/env: ## Salin template env ke .env (root) & apps/web/.env.local
	@test -f .env || cp env.example .env
	@echo "✓ .env (root) siap — dipakai backend Go (make dev/api) & Docker Compose"
	@mkdir -p apps/web
	@test -f apps/web/.env.local || cp apps/web/env.local.example apps/web/.env.local
	@echo "✓ apps/web/.env.local siap — dipakai frontend Next.js (make dev/web)"

dev/api: ## Run Go API in development mode (auto +1 port if busy)
	@port=$$(echo "$${APP_ADDR:-:8080}" | sed 's/.*://'); \
	[ -z "$$port" ] && port=8080; \
	while lsof -nP -iTCP:$$port -sTCP:LISTEN >/dev/null 2>&1; do \
		echo "Port $$port sedang dipakai, mencoba $$((port+1))..."; \
		port=$$((port+1)); \
	done; \
	root_dir="$$(pwd)"; \
	echo "$$port" > "$$root_dir/.dev-api-port"; \
	trap 'rm -f "'"$$root_dir"'/.dev-api-port"' EXIT INT TERM; \
	echo "✓ Go API berjalan di http://localhost:$$port"; \
	cd apps/api && APP_ADDR=":$$port" APP_ALLOWED_ORIGINS="http://localhost:3000,http://localhost:3001,http://localhost:3002,http://localhost:3003,http://localhost,https://localhost" go run ./cmd/api

dev/web: ## Run Next.js in development mode (auto +1 port & link ke dev/api)
	@api_port=8080; \
	if [ -f .dev-api-port ]; then \
		cand=$$(tr -d '[:space:]' < .dev-api-port); \
		[ -n "$$cand" ] && api_port=$$cand; \
	fi; \
	wport=3000; \
	while lsof -nP -iTCP:$$wport -sTCP:LISTEN >/dev/null 2>&1; do \
		echo "Port $$wport sedang dipakai, mencoba $$((wport+1))..."; \
		wport=$$((wport+1)); \
	done; \
	echo "✓ Next.js Web berjalan di http://localhost:$$wport (API → http://localhost:$$api_port/v1)"; \
	cd apps/web && PORT=$$wport GO_API_BASE_URL="http://localhost:$$api_port/v1" NEXT_PUBLIC_APP_URL="http://localhost:$$wport" APP_ALLOWED_ORIGINS="http://localhost:$$wport,http://localhost:3000" NEXT_PUBLIC_API_BASE_URL=/api exec pnpm exec next dev --webpack --port $$wport

build/api: ## Build Go API binary
	cd apps/api && go build -o bin/api ./cmd/api

build/gardactl: ## Build gardactl CLI binary
	cd apps/api && go build -o bin/gardactl ./cmd/gardactl

build/web: ## Build Next.js for production
	cd apps/web && pnpm build

test/api: ## Run all Go tests
	cd apps/api && go test ./... -v -count=1

test/api/short: ## Run short Go tests (no integration)
	cd apps/api && go test ./... -v -count=1 -short

# Paket integrasi: tiap yang memakai Docker (dockertest). Tambahkan paket baru di sini.
INTEGRATION_PACKAGES = ./internal/auth/integration/... ./internal/cold-storage/integration/... ./internal/policy-brief/integration/... ./internal/prediksi/integration/... ./internal/ews/integration/... ./internal/intervensi/integration/... ./internal/spasial/integration/... ./internal/platform/... ./cmd/migrate/... ./internal/harga/integration/... ./internal/lapangan/integration/... ./internal/dashboard/integration/... ./internal/sumber-data/integration/... ./internal/ingestion/integration/... ./pkg/gardactl/... ./pkg/seed/integration/... ./internal/master/integration/... ./internal/audit/integration/... ./internal/ml/integration/...

test/api/integration: ## Run Go integration tests (requires Docker)
	cd apps/api && go test $(INTEGRATION_PACKAGES) -v -count=1

test/rust: ## Tes Rust; tiap berkas tes memakai salinan DB uji sendiri (sekali di awal: scripts/uji/rust.sh siapkan)
	scripts/uji/rust.sh

.PHONY: mobile/periksa mobile/openapi mobile/rilis mobile/alur mobile/beban sqlx/siapkan
mobile/periksa: ## Semua pemeriksaan api-mobile: arsitektur, format, clippy, sqlx, dependensi, tes
	scripts/uji/periksa-mobile.sh

mobile/openapi: ## Tulis ulang kontrak openapi/mobile.json dari kode
	cargo build -q -p api-mobile
	cargo run -q -p api-mobile -- openapi > openapi/mobile.json

mobile/alur: ## Uji alur petugas terhadap citra (IMAGE_TAG) dengan basis data dan kontainer sementara
	python3 scripts/uji/alur_mobile.py

mobile/beban: ## Ukur citra (IMAGE_TAG) di bawah beban: harga satuan, sinkron serentak, foto
	python3 scripts/uji/beban_mobile.py

.PHONY: app/gallery app/goldens app/check app/contract app/bridge app/build/android app/build/ios
app/check: ## Semua pemeriksaan aplikasi dan SDK: arsitektur, format, tipe kontrak, clippy, dependensi, tes
	scripts/app/check.sh

app/test/server: ## SDK terhadap api-mobile di kontainer uji, koneksi diputus-putus (IMAGE_TAG=...)
	scripts/uji/sdk_mobile.py

app/test/simulator: ## Alur utama aplikasi di simulator iOS terhadap api-mobile di kontainer uji (IMAGE_TAG=...)
	scripts/uji/app_mobile.py

app/contract: ## Tulis ulang tipe dan peta galat SDK dari openapi/mobile.json
	cd mobile/sdk && cargo run -q -p contract-codegen && cargo fmt --all

app/bridge: ## Buat ulang jembatan Dart dari mobile/sdk/crates/garda-sdk-ffi
	cd mobile/app && flutter_rust_bridge_codegen generate

app/gallery: ## Galeri semua komponen di simulator atau ponsel yang tersambung (rasa dev)
	cd mobile/app && flutter run --flavor dev -t lib/main_gallery.dart

app/goldens: ## Perbarui gambar golden; hanya di macOS, lalu periksa perbedaannya sebelum commit
	cd mobile/app && TOOLCHAINS=com.apple.dt.toolchain.XcodeDefault flutter test --tags golden --update-goldens

app/build/android: ## APK rilis arm64 dan armv7, lengkap dengan SDK (FLAVOR=dev|staging|prod)
	scripts/app/build.sh android $(FLAVOR)

app/build/ios: ## Aplikasi iOS rilis tanpa tanda tangan, lengkap dengan SDK (FLAVOR=dev|staging|prod)
	scripts/app/build.sh ios $(FLAVOR)

mobile/rilis: ## Catat kontrak sekarang sebagai yang dirilis; sesudah ini perubahan yang merusak menggagalkan mobile/periksa
	python3 scripts/uji/kontrak_mobile.py rilis

sqlx/siapkan: ## Tulis ulang data luring sqlx (.sqlx/) setelah kueri query! berubah
	scripts/uji/sqlx.sh siapkan

test/ml: ## Jalankan tes unit layanan ML (Python, tanpa dependensi)
	cd apps/ml && PYTHONPATH=src python3 -m unittest discover -s tests/unit/inference -t .

test/web: ## Run web unit tests (node:test + tsx)
	cd apps/web && pnpm test

.PHONY: test/crawler test/ml/pipeline pipeline/up pipeline/down pipeline/logs crawler/run crawler/backfill-pihps ml/siklus

# Volume lama garda_mongo_data ditulis MongoDB 8.2 dan tidak bisa dibuka mongo:7, jadi pipeline memakai volume sendiri.
MONGO_VOLUME ?= garda_pipeline_mongo_data
export MONGO_VOLUME

test/crawler: ## Jalankan tes crawler (Python)
	cd apps/crawler && uv run pytest -q

test/ml/pipeline: ## Tes pipeline ML (GARDA_UJI_MONGO_URI mengaktifkan tes integrasi)
	cd apps/ml && uv sync --extra pipeline --extra dev && .venv/bin/python -m pytest

pipeline/up: ## Nyalakan MongoDB, crawler harian, dan worker training per jam
	docker compose --project-directory . -f docker/compose.infra.yaml up -d --wait mongodb
	docker compose --project-directory . -f docker/compose.yaml --profile pipeline up -d --build crawler ml-worker

pipeline/down: ## Hentikan crawler dan worker training (data MongoDB tetap ada)
	docker compose --project-directory . -f docker/compose.yaml --profile pipeline stop crawler ml-worker

pipeline/logs: ## Lihat log crawler dan worker training
	docker compose --project-directory . -f docker/compose.yaml --profile pipeline logs -f crawler ml-worker

crawler/run: ## Jalankan crawl manual sekarang
	docker compose --profile pipeline run --rm crawler python -m garda_crawler run --pemicu MANUAL

PIHPS_DARI ?= 2017-04-01
crawler/backfill-pihps: ## Backfill harga PIHPS (PIHPS_DARI=YYYY-MM-DD, bawaan April 2017)
	docker compose --profile pipeline run --rm crawler python -m garda_crawler backfill --sumber PIHPS --dari $(PIHPS_DARI) --sampai $$(date +%F)

ml/siklus: ## Jalankan satu siklus training sekarang
	docker compose --profile pipeline run --rm ml-worker python -m garda_ml.pipeline run

# Stack harus dinyalakan lewat `make docker/demo/up`: e2e login ke API Go langsung (/api/v1/auth/login) ratusan kali
# per putaran, sedangkan bawaan API membatasi 10 percobaan auth per menit per IP (AUTH_RATE_LIMIT_PER_MENIT).
# Demo menyetelnya ke $(DEMO_AUTH_RATE_LIMIT_PER_MENIT); stack lain harus menyetelnya setinggi itu juga.
test/e2e: ## Uji e2e Playwright terhadap stack Docker yang berjalan (E2E_BASE_URL, bawaan http://localhost:8090)
	cd apps/web && pnpm exec playwright install chromium && pnpm exec playwright test

lint/api: ## Lint Go code
	cd apps/api && golangci-lint run ./...

lint/web: ## Lint Next.js code
	cd apps/web && pnpm lint

gen-module: ## Generate a new module scaffold: make gen-module name=<module>
	@if [ -z "$(name)" ]; then echo "Usage: make gen-module name=<module>"; exit 1; fi
	@bash scripts/gen-module.sh $(name)

# Migrasi dijalankan `api migrate` dari image api, sama seperti saat deploy. Pakai akun pemilik basis data:
# akun aplikasi (DB_APP_USER) tidak berhak mengubah skema.
db/migrate: ## Terapkan migrasi database ke garda-postgres lokal
	@bash scripts/db/migrate-local.sh

db/migrate/down: ## Batalkan satu migrasi terakhir
	cd apps/api && MIGRATIONS_DIR=../../db/migrations go run ./cmd/migrate down

db/migrate/version: ## Cetak versi skema saat ini
	cd apps/api && MIGRATIONS_DIR=../../db/migrations go run ./cmd/migrate version

db/seed/reference: ## Seed data referensi (aman di produksi)
	@for f in db/seeds/reference/*.sql; do \
		docker exec -i garda-postgres sh -c 'psql -q -v ON_ERROR_STOP=1 -U "$$POSTGRES_USER" -d "$$POSTGRES_DB"' <"$$f" >/dev/null || exit 1; done

db/seed/admin: ## Seed akun admin awal (SEED_ADMIN_EMAIL, SEED_ADMIN_PASSWORD)
	cd apps/api && SEEDS_DIR=../../db/seeds go run ./cmd/seed admin

db/seed/demo: ## Isi ulang data demo; hanya ke volume demo (ditolak untuk basis data dev)
	@bash scripts/db/seed-demo.sh

# Menyegarkan kecamatan_aceh.csv dari API bridging wilayah BPS (perlu internet). Hasilnya di-commit; seeder
# master.reference menanamnya. Sumber dan lisensi: apps/api/internal/master/SUMBER.md.
db/impor/kecamatan: ## Impor kecamatan se-Aceh dari BPS ke internal/master/kecamatan_aceh.csv
	cd apps/api && go run ./cmd/gardactl master impor-kecamatan

ctl/ingest: ## Jalankan utilitas CLI gardactl ingest (mis. make ctl/ingest ARGS="daftar")
	cd apps/api && go run ./cmd/gardactl ingest $(ARGS)

ctl/kpi: ## Jalankan utilitas CLI gardactl kpi hitung (mis. make ctl/kpi ARGS="-bulan 2")
	cd apps/api && go run ./cmd/gardactl kpi hitung $(ARGS)

# ── OpenAPI: sumber tunggal packages/contracts/openapi.yaml ─────────────
# apps/api/pkg/swagger/openapi.yaml adalah salinan hasil generasi (go:embed tidak bisa
# membaca di luar paket). Sunting HANYA packages/contracts/openapi.yaml, lalu sinkronkan.
openapi/sync: ## Salin packages/contracts/openapi.yaml ke salinan embed Swagger (apps/api/pkg/swagger)
	cp packages/contracts/openapi.yaml apps/api/pkg/swagger/openapi.yaml

openapi/check: ## Gagal bila salinan embed Swagger berbeda dari sumber tunggal
	@cmp -s packages/contracts/openapi.yaml apps/api/pkg/swagger/openapi.yaml || { echo "Beda: jalankan make openapi/sync"; exit 1; }
	@echo "✓ OpenAPI sinkron"

# ── Backup & restore (scripts/backup, lihat docs/BACKUP.md) ─────
# Berjalan lewat `docker exec` ke container Postgres (PG_CONTAINER, bawaan garda-postgres).
# Ganti PG_CONTAINER/PGUSER/PGDATABASE/BACKUP_DIR lewat environment bila perlu.
db/backup: ## Backup database (pg_dump -Fc + checksum + manifest) ke ./backups
	@sh scripts/backup/backup.sh

db/backup/verify: ## Buktikan backup bisa dipulihkan (restore ke DB sementara, bandingkan, hapus)
	@sh scripts/backup/verify-restore.sh $(if $(FILE),--file $(FILE),)

db/restore: ## Restore dump ke database BARU: make db/restore FILE=backups/x.dump TARGET=garda_pulih
	@if [ -z "$(FILE)" ] || [ -z "$(TARGET)" ]; then echo "Usage: make db/restore FILE=<dump> TARGET=<database baru>"; exit 1; fi
	@sh scripts/backup/restore.sh "$(FILE)" --target-db "$(TARGET)"

# Backup otomatis VM ke S3, pukul 08.00 dan 20.00 WIB (docs/BACKUP.md). ID kosong = backup sah terbaru.
backup/kunci: ## Buat kunci enkripsi backup di secrets/backup (sekali saja)
	@bash scripts/backup/vm.sh kunci

backup/pasang: ## Pasang atau perbarui backup otomatis di VM
	@bash scripts/backup/vm.sh pasang

backup/now: ## Backup VM sekarang: zip, unggah, uji restore
	@bash scripts/backup/vm.sh sekarang

backup/list: ## Daftar backup di S3
	@bash scripts/backup/vm.sh daftar

backup/status: ## Kesehatan, usia, dan kapasitas backup
	@bash scripts/backup/vm.sh status

backup/verify: ## Uji restore sebuah backup tanpa mengubah database: make backup/verify [ID=...]
	@bash scripts/backup/vm.sh verifikasi $(if $(ID),--id $(ID),)

backup/restore: ## Pulihkan database VM dari backup: make backup/restore [ID=...]
	@bash scripts/backup/vm.sh pulihkan $(if $(ID),--id $(ID),) $(if $(TANPA_BACKUP_AWAL),--tanpa-backup-awal,)

backup/undo: ## Batalkan pemulihan terakhir (aktifkan lagi database sebelumnya)
	@bash scripts/backup/vm.sh kembalikan

backup/uji: ## Uji skrip backup dengan PostgreSQL sementara dan S3 tiruan
	@python3 scripts/backup/uji_backup.py

docker/backup/up: ## Nyalakan backup terjadwal lokal saja (VM memakai backup/pasang)
	docker compose --project-directory . -f docker/compose.infra.yaml --profile backup up -d backup

# ── Docker Compose targets ──────────────────────────────────────────────

docker/infra/up: ## Start infrastructure services (Postgres, Redis, MongoDB, pgAdmin)
	docker compose --project-directory . -f docker/compose.infra.yaml up -d

docker/infra/down: ## Stop infrastructure services
	docker compose --project-directory . -f docker/compose.infra.yaml down

docker/infra/logs: ## View infrastructure logs
	docker compose --project-directory . -f docker/compose.infra.yaml logs -f

docker/app/up: ## Migrasi, worker sampai sehat, lalu layanan lain (urutan yang sama dengan deploy)
	@bash scripts/db/migrate-local.sh
	docker compose --project-directory . -f docker/compose.yaml up -d --wait worker
	docker compose --project-directory . -f docker/compose.yaml up -d

docker/app/down: ## Stop application services
	docker compose --project-directory . -f docker/compose.yaml down

docker/app/logs: ## View application logs
	docker compose --project-directory . -f docker/compose.yaml logs -f

docker/up: ## Start all services (infra + app)
	@echo "=== Starting infrastructure services ==="
	docker compose --project-directory . -f docker/compose.infra.yaml up -d --wait
	@echo "=== Starting application services ==="
	@$(MAKE) docker/app/up
	@echo ""
	@echo "✓ Semua layanan berjalan. Akses:"
	@echo "   Frontend : https://localhost"
	@echo "   API      : https://localhost/api"
	@echo "   Health   : https://localhost/healthz"
	@echo "   pgAdmin  : http://localhost:5050 (admin@gardainflasi.id / admin)"
	@echo "   MongoDB  : localhost:27017"

docker/down: ## Stop all services (app + infra)
	docker compose --project-directory . -f docker/compose.yaml down
	docker compose --project-directory . -f docker/compose.infra.yaml down

docker/rebuild: ## Rebuild and restart all services
	docker compose --project-directory . -f docker/compose.yaml build --no-cache
	docker compose --project-directory . -f docker/compose.infra.yaml up -d
	docker compose --project-directory . -f docker/compose.yaml up -d

# Demo lengkap (infra + migrasi + seed + aplikasi) di port host alternatif supaya
# tidak bentrok dengan proyek lain. Ganti dengan mis. `make docker/demo/up DEMO_CADDY_HTTP_PORT=9000`.
DEMO_POSTGRES_PORT ?= 5433
DEMO_REDIS_PORT ?= 6380
DEMO_CADDY_HTTP_PORT ?= 8090
DEMO_CADDY_HTTPS_PORT ?= 8453
DEMO_POSTGRES_VOLUME ?= garda_demo_postgres_data
DEMO_REDIS_VOLUME ?= garda_demo_redis_data
DEMO_MAILPIT_PORT ?= 8025
DEMO_PGADMIN_PORT ?= 5050
DEMO_MONGO_PORT ?= 27017
DEMO_PGADMIN_VOLUME ?= garda_demo_pgadmin_data
DEMO_MONGO_VOLUME ?= garda_demo_mongo_data
# Mock OIDC (profil sso-mock) untuk "Masuk dengan Google" di demo/e2e. Penerbit http://sso.localhost:<port>/default
# harus sama bagi browser (loopback host) dan container api (alias jaringan); lihat docker/compose.yaml.
DEMO_SSO_MOCK_PORT ?= 8089
# Batas percobaan auth per menit per IP di API Go (login, OTP, lupa/atur ulang kata sandi, SSO; bawaan produksi 10).
# e2e (make test/e2e) login ke /api/v1/auth/login langsung ratusan kali per putaran dari satu IP: demo wajib
# memakai nilai tinggi ini, atau e2e kena 429. Jangan dipakai di produksi.
DEMO_AUTH_RATE_LIMIT_PER_MENIT ?= 100000
# Profil mailpit dan sso-mock ditambahkan ke profil yang sudah disetel (mis. backup), bukan menggantinya.
comma := ,
DEMO_PROFILES = $(if $(COMPOSE_PROFILES),$(COMPOSE_PROFILES)$(comma))mailpit$(comma)sso-mock
DEMO_ENV = POSTGRES_VOLUME=$(DEMO_POSTGRES_VOLUME) REDIS_VOLUME=$(DEMO_REDIS_VOLUME) POSTGRES_PORT=$(DEMO_POSTGRES_PORT) REDIS_PORT=$(DEMO_REDIS_PORT) \
	PGADMIN_PORT=$(DEMO_PGADMIN_PORT) MONGO_PORT=$(DEMO_MONGO_PORT) \
	PGADMIN_VOLUME=$(DEMO_PGADMIN_VOLUME) MONGO_VOLUME=$(DEMO_MONGO_VOLUME) \
	CADDY_HTTP_PORT=$(DEMO_CADDY_HTTP_PORT) CADDY_HTTPS_PORT=$(DEMO_CADDY_HTTPS_PORT) \
	APP_ALLOWED_ORIGINS=http://localhost:$(DEMO_CADDY_HTTP_PORT),https://localhost:$(DEMO_CADDY_HTTPS_PORT) \
	APP_PUBLIC_URL=http://localhost:$(DEMO_CADDY_HTTP_PORT) \
	COMPOSE_PROFILES=$(DEMO_PROFILES) MAILPIT_PORT=$(DEMO_MAILPIT_PORT) \
	SMTP_HOST=mailpit SMTP_PORT=1025 SMTP_USERNAME= SMTP_PASSWORD= SMTP_FROM=noreply@gardainflasi.id \
	SSO_MOCK_PORT=$(DEMO_SSO_MOCK_PORT) SSO_GOOGLE_CLIENT_ID=garda-demo SSO_GOOGLE_CLIENT_SECRET=garda-demo-secret \
	SSO_GOOGLE_ISSUER=http://sso.localhost:$(DEMO_SSO_MOCK_PORT)/default SSO_GOOGLE_HOSTED_DOMAIN= \
	SSO_GOOGLE_REDIRECT_URL=http://localhost:$(DEMO_CADDY_HTTP_PORT)/api/auth/sso/google/callback \
	COOKIE_SECURE=false \
	AUTH_RATE_LIMIT_PER_MENIT=$(DEMO_AUTH_RATE_LIMIT_PER_MENIT) \
	API_RATE_LIMIT_IP_PER_MENIT=$(DEMO_AUTH_RATE_LIMIT_PER_MENIT) API_RATE_LIMIT_PENGGUNA_PER_MENIT=$(DEMO_AUTH_RATE_LIMIT_PER_MENIT) \
	API_RATE_LIMIT_ADMIN_PER_MENIT=$(DEMO_AUTH_RATE_LIMIT_PER_MENIT) \
	NEXT_PUBLIC_DEFAULT_DATA_ENV=staging LAPANGAN_WEB=aktif

docker/demo/up: ## Nyalakan demo di volume sendiri: infra, migrasi, data referensi dan demo, lalu aplikasi (stack dev harus mati)
	@bash scripts/db/tolak-timpa-dev.sh
	$(DEMO_ENV) docker compose --project-directory . -f docker/compose.infra.yaml up -d --wait
	$(DEMO_ENV) docker compose --project-directory . -f docker/compose.yaml build
	@$(DEMO_ENV) bash scripts/db/migrate-local.sh
	@$(DEMO_ENV) bash scripts/db/seed-demo.sh
	$(DEMO_ENV) docker compose --project-directory . -f docker/compose.yaml up -d --wait worker
	$(DEMO_ENV) docker compose --project-directory . -f docker/compose.yaml up -d api worker ml web caddy mailpit sso-mock
	@echo ""
	@echo "✓ Demo berjalan: http://localhost:$(DEMO_CADDY_HTTP_PORT)  (login: superadmin@gardainflasi.id / Garda2024!)"
	@echo "  Kotak masuk email (Mailpit): http://localhost:$(DEMO_MAILPIT_PORT)"
	@echo "  pgAdmin (PostgreSQL Web UI): http://localhost:$(DEMO_PGADMIN_PORT)  (admin@gardainflasi.id / admin)"

docker/demo/down: ## Matikan demo (data tetap di volume)
	$(DEMO_ENV) docker compose --project-directory . -f docker/compose.yaml down
	$(DEMO_ENV) docker compose --project-directory . -f docker/compose.infra.yaml down

clean: ## Clean build artifacts
	rm -rf apps/api/bin
	rm -rf apps/web/.next

# ── Deploy targets (build di Mac → transfer → jalankan di VM) ───────────
# Semua target memakai scripts/deploy/*.sh. Lihat docs/DEPLOYMENT.md.

deploy: ## Full/selective deploy: sync → build di VM → hapus source → up (ARGS=--only=web,crawler,ml-worker dsb)
	@env -u NEXT_PUBLIC_API_BASE_URL -u NEXT_PUBLIC_APP_URL bash scripts/deploy/deploy.sh $(ARGS)

deploy/sync: ## Sync source & compose sementara ke VM (.build-src)
	@bash scripts/deploy/sync-source.sh $(ARGS)

deploy/build: ## Build image lokal (ARGS=--only=api,web,caddy --no-cache)
	@env -u NEXT_PUBLIC_API_BASE_URL -u NEXT_PUBLIC_APP_URL bash scripts/deploy/build-local.sh $(ARGS)

deploy/save: ## Save image ke dist/garda-images-<sha>.tar.gz
	@bash scripts/deploy/save-images.sh $(ARGS)

deploy/transfer: ## Transfer artefak ke VM via rsync/SSH
	@bash scripts/deploy/transfer.sh $(ARGS)

deploy/init-env: ## Buat .env.deploy dari template
	@test -f .env.deploy || cp .env.deploy.example .env.deploy
	@echo "✓ .env.deploy siap — edit nilainya lalu jalankan: make deploy/init-vm && make deploy"

deploy/init-vm: ## Bootstrap VM (grup docker, direktori, .env produksi VM)
	@bash scripts/deploy/init-server.sh $(ARGS)

deploy/sync-caddy: ## Sinkronkan Caddyfile gateway existing + reload Cloudflare TLS
	@bash scripts/deploy/sync-caddy.sh $(ARGS)

deploy/remote: ## Jalankan deploy di VM saja (tanpa build/transfer)
	@bash scripts/deploy/deploy.sh --skip-build --skip-transfer $(ARGS)

deploy/uji: ## Uji urutan deploy (migrasi, worker, lalu layanan lain) dengan docker tiruan, tanpa server
	@bash scripts/uji/urutan-deploy.sh

deploy/prune: ## Prune image & tarball lama (keep N terakhir)
	@bash scripts/rollback/keep-last-n-images.sh $(ARGS)

rollback: ## Rollback ke deploy sebelumnya (ARGS=--to=<sha>)
	@bash scripts/deploy/rollback.sh $(ARGS)

status: ## Status service di VM + resource usage
	@bash scripts/deploy/status.sh $(ARGS)

logs: ## Tail logs dari VM (SERVICE=api|worker|ml|web|caddy TAIL=200)
	@SERVICE=$(SERVICE) TAIL=$(TAIL) bash scripts/deploy/logs.sh $(ARGS)

mongo/tunnel: ## Buka SSH tunnel dari Mac (127.0.0.1:27018) ke MongoDB produksi di VM
	@bash scripts/deploy/mongo-tunnel.sh $(ARGS)

