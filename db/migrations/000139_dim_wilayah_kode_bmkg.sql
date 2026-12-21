-- +goose Up
-- Tiga kode desa lama tidak dikenal BMKG (HTTP 404), sehingga kabupatennya tidak pernah punya prakiraan.
UPDATE dim_wilayah SET kode_bmkg_adm4 = '11.12.02.2001', diperbarui_pada = now() WHERE kode_bps = '1112';
UPDATE dim_wilayah SET kode_bmkg_adm4 = '11.15.01.2003', diperbarui_pada = now() WHERE kode_bps = '1115';
UPDATE dim_wilayah SET kode_bmkg_adm4 = '11.72.01.2007', diperbarui_pada = now() WHERE kode_bps = '1172';

-- +goose Down
UPDATE dim_wilayah SET kode_bmkg_adm4 = '11.12.01.2001', diperbarui_pada = now() WHERE kode_bps = '1112';
UPDATE dim_wilayah SET kode_bmkg_adm4 = '11.15.01.2001', diperbarui_pada = now() WHERE kode_bps = '1115';
UPDATE dim_wilayah SET kode_bmkg_adm4 = '11.72.01.2001', diperbarui_pada = now() WHERE kode_bps = '1172';
