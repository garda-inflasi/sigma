import { bffFetch } from "@/lib/api/client";
import {
  BELUM_TERDAFTAR,
  buatPasskey,
  GalatPasskey,
  ingatKunci,
  kunciPerangkat,
  lupakanKunci,
  namaPerangkat,
  pakaiPasskey,
  type OpsiDaftar,
  type OpsiMasuk,
} from "@/lib/auth/passkey";

export interface PasskeyWire {
  id: string;
  nama: string;
  dibuat_pada: string;
  terakhir_dipakai: string | null;
}

export interface Passkey {
  id: string;
  nama: string;
  dibuatPada: string;
  terakhirDipakai?: string;
}

const toPasskey = (w: PasskeyWire): Passkey => ({
  id: w.id,
  nama: w.nama,
  dibuatPada: w.dibuat_pada,
  terakhirDipakai: w.terakhir_dipakai ?? undefined,
});

const kirim = <T>(jalur: string, isi: unknown) =>
  bffFetch<T>(`/api/auth/passkey${jalur}`, {
    method: "POST",
    body: JSON.stringify(isi),
  });

/** Passkey akun sendiri; semua lewat Route Handler BFF. */
export const passkeyKlien = {
  daftar: async (): Promise<Passkey[]> =>
    (await bffFetch<PasskeyWire[]>("/api/auth/passkey")).map(toPasskey),

  /** Kata sandi dulu, lalu sidik jari, lalu kunci publiknya disimpan. */
  daftarkan: async (password: string): Promise<Passkey> => {
    const { opsi } = await kirim<{ opsi: OpsiDaftar }>("/daftar/mulai", {
      password,
    });
    const kredensial = await buatPasskey(opsi);
    const passkey = toPasskey(
      await kirim<PasskeyWire>("/daftar/selesai", {
        kredensial,
        nama: namaPerangkat(navigator.userAgent),
      }),
    );
    ingatKunci({
      passkey: passkey.id,
      kredensial: kredensial.id,
      pemilik: opsi.user.id,
    });
    return passkey;
  },

  hapus: async (id: string): Promise<void> => {
    await bffFetch(`/api/auth/passkey/${encodeURIComponent(id)}`, {
      method: "DELETE",
    });
    lupakanKunci(id);
  },

  masuk: async (redirect: string): Promise<{ tujuan: string }> => {
    if (kunciPerangkat().length === 0) throw new GalatPasskey(BELUM_TERDAFTAR);
    const { opsi } = await kirim<{ opsi: OpsiMasuk }>("/masuk/mulai", {});
    const kredensial = await pakaiPasskey(opsi);
    return kirim<{ tujuan: string }>("/masuk/selesai", { kredensial, redirect });
  },
};
