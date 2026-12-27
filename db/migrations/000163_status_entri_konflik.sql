-- Entri petugas lapangan yang bentrok dengan harga petugas lain disimpan sebagai KONFLIK sampai pemiliknya menyelesaikannya.
-- Berkas sendiri: PostgreSQL menolak nilai enum baru dipakai dalam transaksi yang menambahkannya (lihat 000164).

-- +goose Up
-- +goose StatementBegin
ALTER TYPE status_entri ADD VALUE IF NOT EXISTS 'KONFLIK';
-- +goose StatementEnd

-- +goose Down
-- Nilai enum tidak bisa dihapus. Nilai yang tersisa tidak mengganggu kode lama selama tidak ada baris yang memakainya.
-- +goose StatementBegin
SELECT 1;
-- +goose StatementEnd
