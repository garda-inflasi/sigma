import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { z } from "zod";
import { maskEmail, maskIpPartial, maskPhone, maskSecretHint } from "./mask";
import {
  hasCsvFormulaPrefix,
  safeCode,
  safeDateIso,
  safeEmail,
  safeHttpUrl,
  safeMultiline,
  safeName,
  safePhoneE164,
  safePositiveInt,
  safePriceIdr,
  safeSingleLine,
  safeUuid,
  sanitizeCsvCell,
} from "./owasp";

describe("OWASP input validation (owasp.ts)", () => {
  it("menolak byte NUL, CRLF, kontrol ASCII, bidi override, zero-width, dan tag HTML", () => {
    const s = safeSingleLine(50, 1, "Nama");
    assert.equal(s.safeParse("Budi\0Santoso").success, false);
    assert.equal(s.safeParse("Budi\r\nEvil").success, false);
    assert.equal(s.safeParse("Budi\x07").success, false);
    assert.equal(s.safeParse("Budi\u202EEvil").success, false);
    assert.equal(s.safeParse("Budi\u200BZero").success, false);
    assert.equal(s.safeParse("<script>alert(1)</script>").success, false);
    assert.equal(s.safeParse("javascript:alert(1)").success, false);
    assert.equal(s.parse("  Pasar Peunayong  "), "Pasar Peunayong");
  });

  it("mengizinkan newline pada multiline tetapi tetap memblokir skrip berbahaya", () => {
    const plain = safeMultiline(200, 1, "Catatan", false);
    assert.equal(plain.safeParse("Baris 1\nBaris 2").success, true);
    assert.equal(plain.safeParse("<b>tebal</b>").success, false);

    const md = safeMultiline(200, 1, "Isi", true);
    assert.equal(md.safeParse("## Judul\n> Kutipan").success, true);
    assert.equal(md.safeParse("<script>alert(1)</script>").success, false);
    assert.equal(md.safeParse("<img onerror=alert(1)>").success, false);
  });

  it("memvalidasi email, telepon, kode, URL, tanggal, UUID, harga, dan .strict()", () => {
    assert.equal(safeName(100).safeParse("Dr. Cut Nyak Dien, S.E.").success, true);
    assert.equal(safeName(100).safeParse("Cut; DROP TABLE users").success, false);

    assert.equal(safeCode(16, 2).parse("11.71"), "11.71");
    assert.equal(safeCode(16, 2).safeParse("../etc").success, false);

    assert.equal(safeEmail.parse("  Budi@GardaInflasi.ID "), "budi@gardainflasi.id");
    assert.equal(safeEmail.safeParse("bad@domain").success, false);

    assert.equal(safePhoneE164.parse("+62 812-3456-7890"), "+6281234567890");
    assert.equal(safePhoneE164.safeParse("1234").success, false);

    assert.equal(safePositiveInt(100).safeParse(50).success, true);
    assert.equal(safePositiveInt(100).safeParse(0).success, false);
    assert.equal(safePriceIdr.safeParse(15000).success, true);
    assert.equal(safePriceIdr.safeParse(-10).success, false);

    assert.equal(safeDateIso.safeParse("2026-02-28").success, true);
    assert.equal(safeDateIso.safeParse("2026-02-31").success, false);

    assert.equal(safeUuid.safeParse("550e8400-e29b-41d4-a716-446655440000").success, true);
    assert.equal(safeUuid.safeParse("invalid").success, false);

    assert.equal(safeHttpUrl(true).safeParse("https://push.example.com/a").success, true);
    assert.equal(safeHttpUrl(true).safeParse("http://push.example.com/a").success, false);
    assert.equal(safeHttpUrl(false).safeParse("https://u:p@example.com").success, false);

    const strictSchema = z.object({ nama: safeName(80) }).strict();
    assert.equal(strictSchema.safeParse({ nama: "Ayu", role: "ADMIN_SISTEM" }).success, false);
  });

  it("menetralkan CSV formula injection", () => {
    assert.equal(hasCsvFormulaPrefix("=CMD|' /C calc'!A0"), true);
    assert.equal(hasCsvFormulaPrefix("Budi"), false);
    assert.equal(sanitizeCsvCell("=1+1"), "'=1+1");
    assert.equal(sanitizeCsvCell("+1+1"), "'+1+1");
    assert.equal(sanitizeCsvCell("-1+1"), "'-1+1");
    assert.equal(sanitizeCsvCell("@SUM(A1)"), "'@SUM(A1)");
  });
});

describe("UU PDP masking parity (mask.ts)", () => {
  it("cocok 1:1 dengan crates/kernel/src/pii.rs", () => {
    assert.equal(maskPhone(""), "");
    assert.equal(maskPhone("123456"), "******");
    assert.equal(maskPhone("+6281234567890"), "+62********890");

    assert.equal(maskEmail(""), "");
    assert.equal(maskEmail("budi@gardainflasi.id"), "b***@gardainflasi.id");
    assert.equal(maskEmail("not-email"), "***");

    assert.equal(maskSecretHint(""), "");
    assert.equal(maskSecretHint("abcd"), "****");
    assert.equal(maskSecretHint("sk-123456wxyz"), "****wxyz");

    assert.equal(maskIpPartial("192.168.10.5"), "192.168.x.x");
    assert.equal(maskIpPartial("2001:db8:85a3::1"), "2001:db8:*");
  });
});
