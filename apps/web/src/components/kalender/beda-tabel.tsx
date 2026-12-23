import type { BarisBeda } from "@/lib/kalender/aksi";

const TH =
  "border-b border-border bg-secondary px-3 py-2 text-[11px] font-medium tracking-wide text-muted-foreground uppercase";
const TD = "border-b border-border px-3 py-2 [overflow-wrap:anywhere]";

/** Perbandingan isi: sebelum → sesudah. Peristiwa baru hanya menampilkan isinya. */
export function BedaTabel({
  baris,
  baru,
}: {
  baris: BarisBeda[];
  baru: boolean;
}) {
  if (baris.length === 0)
    return (
      <p className="text-xs text-muted-foreground">Tidak ada perubahan isi.</p>
    );
  return (
    <div className="scrollbar-thin overflow-x-auto rounded-lg border border-border">
      <table
        aria-label={
          baru ? "Isi peristiwa baru" : "Perbandingan sebelum dan sesudah"
        }
        className="w-full text-left text-[13px] [&_tbody_tr:last-child>*]:border-b-0"
      >
        <thead>
          <tr>
            <th scope="col" className={TH}>
              Bidang
            </th>
            {!baru && (
              <th scope="col" className={TH}>
                Sebelum
              </th>
            )}
            <th scope="col" className={TH}>
              {baru ? "Isi" : "Sesudah"}
            </th>
          </tr>
        </thead>
        <tbody>
          {baris.map((b) => (
            <tr key={b.bidang} className="align-top">
              <th scope="row" className={`${TD} font-normal whitespace-nowrap`}>
                {b.bidang}
              </th>
              {!baru && (
                <td className={`${TD} text-defisit-ink dark:text-rose-300`}>
                  {b.sebelum}
                </td>
              )}
              <td
                className={
                  baru ? TD : `${TD} text-normal-ink dark:text-emerald-300`
                }
              >
                {b.sesudah}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
