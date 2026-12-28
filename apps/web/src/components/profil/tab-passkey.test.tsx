/** Tab Passkey dan tombol masuknya, dengan sensor palsu di `navigator.credentials`. */
import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import { MasukPasskey } from "@/app/(auth)/masuk/masuk-passkey";
import {
  dariBase64Url,
  ingatKunci,
  keBase64Url,
  kunciPerangkat,
  namaPerangkat,
} from "@/lib/auth/passkey";
import {
  galatApi,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { TabPasskey } from "./tab-passkey";

const biner = (...b: number[]) => new Uint8Array(b).buffer;
const LAPTOP = {
  id: "pk-1",
  nama: "Chrome di macOS",
  dibuat_pada: "2026-12-28T02:00:00Z",
  terakhir_dipakai: null,
};

let api: FetchPalsu;
let sensor: { create?: () => unknown; get?: (o: CredentialRequestOptions) => unknown };

function pasangSensor(ada: boolean) {
  Object.defineProperty(window, "PublicKeyCredential", {
    configurable: true,
    value: {
      isUserVerifyingPlatformAuthenticatorAvailable: async () => ada,
    },
  });
  Object.defineProperty(navigator, "credentials", {
    configurable: true,
    value: {
      create: async () => sensor.create?.(),
      get: async (o: CredentialRequestOptions) => sensor.get?.(o),
    },
  });
}
const ditolak = () => {
  throw Object.assign(new Error("x"), { name: "NotAllowedError" });
};

beforeEach(() => {
  localStorage.clear();
  sensor = {};
  pasangSensor(true);
});
afterEach(() => api?.pulihkan());

describe("TabPasskey", () => {
  it("mendaftarkan perangkat: kata sandi, sidik jari, lalu tampil di daftar dan bisa dihapus", async () => {
    let daftar: unknown[] = [];
    api = pasangFetchPalsu({
      "GET /api/auth/passkey": () => daftar,
      "POST /api/auth/passkey/daftar/mulai": {
        opsi: {
          challenge: "AQID",
          rp: { name: "Garda" },
          user: { id: "BAUG", name: "a", displayName: "A" },
          pubKeyCredParams: [],
        },
      },
      "POST /api/auth/passkey/daftar/selesai": () => {
        daftar = [LAPTOP];
        return LAPTOP;
      },
      "DELETE /api/auth/passkey/pk-1": () => {
        daftar = [];
        return { success: true };
      },
    });
    sensor.create = () => ({
      id: "Bwg",
      rawId: biner(7, 8),
      type: "public-key",
      response: { attestationObject: biner(1), clientDataJSON: biner(2) },
    });
    const { user } = renderHalaman(<TabPasskey />);

    await screen.findByText("Belum ada perangkat yang terdaftar.");
    await user.click(
      await screen.findByRole("button", { name: "Daftarkan perangkat ini" }),
    );
    await user.type(
      await screen.findByLabelText("Kata sandi (untuk mengonfirmasi)"),
      "rahasia",
    );
    await user.click(
      screen.getByRole("button", { name: "Lanjut ke sidik jari" }),
    );

    const baris = await screen.findByRole("list", {
      name: "Perangkat terdaftar",
    });
    assert.ok(within(baris).getByText("Chrome di macOS"));
    const simpan = api.panggilan.find((p) => p.path.endsWith("/selesai"));
    assert.equal(
      (simpan?.body as { kredensial: { rawId: string } }).kredensial.rawId,
      "Bwg",
    );

    assert.deepEqual(kunciPerangkat(), [
      { passkey: "pk-1", kredensial: "Bwg", pemilik: "BAUG" },
    ]);

    await user.click(
      screen.getByRole("button", { name: "Hapus Chrome di macOS" }),
    );
    await user.click(await screen.findByRole("button", { name: "Ya, hapus" }));
    await screen.findByText("Belum ada perangkat yang terdaftar.");
    assert.deepEqual(kunciPerangkat(), []);
  });

  it("perangkat tanpa sensor tidak ditawari mendaftar", async () => {
    pasangSensor(false);
    api = pasangFetchPalsu({ "GET /api/auth/passkey": [] });
    renderHalaman(<TabPasskey />);
    await screen.findByText(/tidak punya sensor sidik jari/);
    assert.equal(
      screen.queryByRole("button", { name: "Daftarkan perangkat ini" }),
      null,
    );
  });
});

describe("MasukPasskey", () => {
  const mulai = { opsi: { challenge: "AQID", allowCredentials: [] } };

  it("perangkat yang belum didaftarkan diberi petunjuk tanpa membuka dialog peramban", async () => {
    api = pasangFetchPalsu({ "POST /api/auth/passkey/masuk/mulai": mulai });
    let dibuka = false;
    sensor.get = () => (dibuka = true);
    const { user } = renderHalaman(<MasukPasskey redirect="/" />);
    const tombol = await screen.findByRole("button", {
      name: "Masuk dengan sidik jari",
    });
    assert.ok(screen.getByText(/Daftarkan dulu laptop ini/));
    await user.click(tombol);
    await screen.findByText(/Laptop ini belum didaftarkan/);
    assert.equal(dibuka, false);
    assert.equal(api.panggilan.length, 0);
  });

  it("dibatalkan: pesannya bisa dicoba lagi", async () => {
    ingatKunci({ passkey: "pk-1", kredensial: "Bwg", pemilik: "BAUG" });
    api = pasangFetchPalsu({ "POST /api/auth/passkey/masuk/mulai": mulai });
    sensor.get = ditolak;
    const { user } = renderHalaman(<MasukPasskey redirect="/" />);
    await user.click(
      await screen.findByRole("button", { name: "Masuk dengan sidik jari" }),
    );
    await screen.findByText(/Dibatalkan atau waktunya habis/);
  });

  it("menandatangani tantangan server; penolakan server tampil apa adanya", async () => {
    const pesan = "Perangkat tidak dikenali.";
    api = pasangFetchPalsu({
      "POST /api/auth/passkey/masuk/mulai": mulai,
      "POST /api/auth/passkey/masuk/selesai": () => galatApi(401, pesan),
    });
    ingatKunci({ passkey: "pk-1", kredensial: "Bwg", pemilik: "BAUG" });
    let tantangan = "";
    let diminta: PublicKeyCredentialDescriptor[] | undefined;
    sensor.get = (o) => {
      tantangan = keBase64Url(o.publicKey!.challenge as ArrayBuffer);
      diminta = o.publicKey!.allowCredentials;
      return {
        id: "Bwg",
        rawId: biner(7, 8),
        type: "public-key",
        response: {
          authenticatorData: biner(1),
          clientDataJSON: biner(2),
          signature: biner(3),
          userHandle: null,
        },
      };
    };
    const { user } = renderHalaman(<MasukPasskey redirect="/data/harga" />);
    await user.click(
      await screen.findByRole("button", { name: "Masuk dengan sidik jari" }),
    );
    await screen.findByText(pesan);
    assert.equal(tantangan, "AQID");
    const kirim = api.panggilan.find((p) => p.path.endsWith("/selesai"));
    const isi = kirim?.body as {
      redirect: string;
      kredensial: { response: { userHandle: string } };
    };
    assert.equal(isi.redirect, "/data/harga");
    assert.equal(isi.kredensial.response.userHandle, "BAUG");
    // Kuncinya disebut dan hanya sensor bawaan: peramban tidak menawarkan HP atau kode QR.
    assert.deepEqual(
      diminta?.map((d) => [keBase64Url(d.id as ArrayBuffer), d.transports]),
      [["Bwg", ["internal"]]],
    );
  });

  it("tidak tampil di perangkat tanpa sensor", async () => {
    pasangSensor(false);
    api = pasangFetchPalsu();
    renderHalaman(<MasukPasskey redirect="/" />);
    await waitFor(() => assert.equal(screen.queryByTestId("masuk-passkey"), null));
  });
});

describe("passkey: bantuan", () => {
  it("base64url bolak-balik dan nama perangkat", () => {
    const data = Uint8Array.from({ length: 256 }, (_, i) => i);
    const teks = keBase64Url(data.buffer);
    assert.doesNotMatch(teks, /[+/=]/);
    assert.deepEqual(dariBase64Url(teks), data);
    const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)";
    assert.equal(namaPerangkat(`${mac} Chrome/140 Safari/537`), "Chrome di macOS");
    assert.equal(namaPerangkat(`${mac} Version/19 Safari/605`), "Safari di macOS");
    assert.equal(namaPerangkat(""), "Peramban");
  });
});
