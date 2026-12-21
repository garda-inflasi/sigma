/**
 * Helper masking PII tampilan/ekspor yang konsisten 1:1 dengan `crates/kernel/src/pii.rs` (UU PDP).
 */

export function maskPhone(phone: string | null | undefined): string {
  if (!phone) return "";
  const chars = Array.from(phone);
  const n = chars.length;
  if (n === 0) return "";
  const head = 3;
  const tail = 3;
  if (n <= head + tail) return "*".repeat(n);
  return `${chars.slice(0, head).join("")}${"*".repeat(n - head - tail)}${chars.slice(n - tail).join("")}`;
}

export function maskEmail(email: string | null | undefined): string {
  if (!email) return "";
  const trimmed = email.trim();
  if (!trimmed) return "";
  const at = trimmed.indexOf("@");
  if (at === -1) return "***";
  const local = trimmed.slice(0, at);
  const domain = trimmed.slice(at + 1);
  if (!local) return `***@${domain}`;
  const first = Array.from(local)[0];
  return `${first}***@${domain}`;
}

export function maskSecretHint(secret: string | null | undefined): string {
  if (!secret) return "";
  const chars = Array.from(secret);
  const n = chars.length;
  if (n === 0) return "";
  if (n <= 4) return "****";
  return `****${chars.slice(n - 4).join("")}`;
}

export function maskIpPartial(ip: string | null | undefined): string {
  if (!ip) return "";
  const trimmed = ip.trim();
  if (!trimmed) return "";
  if (trimmed.includes(".") && !trimmed.includes(":")) {
    const parts = trimmed.split(".");
    if (parts.length === 4) return `${parts[0]}.${parts[1]}.x.x`;
  }
  if (trimmed.includes(":")) {
    const segs = trimmed.split(":");
    if (segs.length >= 2) return `${segs[0]}:${segs[1]}:*`;
  }
  return "x.x.x.x";
}
