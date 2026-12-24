-- +goose Up
-- +goose StatementBegin
-- Pesan alert menyimpan "(1 hari lagi)" yang menjadi salah keesokan harinya. Hitungan mundur itu diganti tanggal
-- peristiwanya, diambil dari Kalender Aceh: peristiwa bernama sama yang terdekat setelah alert dibuat. Alert yang
-- peristiwanya tidak ditemukan kehilangan hitungannya saja.
WITH lama AS (
    SELECT a.id, a.dibuat_pada, a.meta->>'kalender' AS teks,
           substring(a.meta->>'kalender' FROM '^menjelang (.*) \(\d+ hari lagi\)$') AS nama
      FROM ews_alert a
     WHERE a.meta->>'kalender' ~ '^menjelang .* \(\d+ hari lagi\)$'
), baru AS (
    SELECT l.id, l.teks,
           'menjelang ' || l.nama || COALESCE((
               SELECT ' (' || EXTRACT(DAY FROM p.tanggal_mulai)::int || ' '
                      || (ARRAY['Jan','Feb','Mar','Apr','Mei','Jun','Jul','Agu','Sep','Okt','Nov','Des'])
                         [EXTRACT(MONTH FROM p.tanggal_mulai)::int]
                      || ' ' || EXTRACT(YEAR FROM p.tanggal_mulai)::int || ')'
                 FROM kalender_peristiwa p
                WHERE p.nama = l.nama AND p.status = 'DISETUJUI'
                  AND p.tanggal_mulai >= (l.dibuat_pada AT TIME ZONE 'Asia/Jakarta')::date
                ORDER BY p.tanggal_mulai LIMIT 1), '') AS teks_baru
      FROM lama l
)
UPDATE ews_alert a
   SET pesan = replace(a.pesan, b.teks, b.teks_baru),
       meta = jsonb_set(a.meta, '{kalender}', to_jsonb(b.teks_baru))
  FROM baru b
 WHERE a.id = b.id;
-- +goose StatementEnd

-- +goose Down
-- Hitungan mundur lama tidak dapat dan tidak perlu dipulihkan.
SELECT 1;
