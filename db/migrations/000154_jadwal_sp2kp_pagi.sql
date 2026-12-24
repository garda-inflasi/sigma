-- SP2KP ikut slot harian 06:00 WIB. Harga suatu hari terbit pada sore hari itu juga, jadi crawl 08:00 hanya membuat
-- training pagi memakai harga dua hari lalu.
UPDATE sumber_data SET jadwal_cron = '0 6 * * *' WHERE kode = 'SRC-SP2KP' AND jadwal_cron = '0 8 * * 1-6';
