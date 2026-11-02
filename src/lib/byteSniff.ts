/**
 * base64 字节解码与图片类型嗅探（抓包详情与工作台响应面板共用）。
 *
 * @author duanwei
 */

export function b64ToBytes(b64: string, maxBytes = 0): Uint8Array | null {
  try {
    let s = b64.replace(/\s+/g, "");
    if (maxBytes > 0) {
      const need = Math.ceil(maxBytes / 3) * 4;
      if (s.length > need) s = s.slice(0, need);
    }
    // atob 需要 4 对齐；截断时去掉不完整尾部
    s = s.slice(0, s.length - (s.length % 4));
    if (!s) return null;
    const bin = atob(s);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  } catch {
    return null;
  }
}

export function sniffImageMimeFromBytes(bytes: Uint8Array | null | undefined): string | null {
  if (!bytes || bytes.length < 2) return null;
  if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return "image/jpeg";
  if (
    bytes.length >= 8 &&
    bytes[0] === 0x89 &&
    bytes[1] === 0x50 &&
    bytes[2] === 0x4e &&
    bytes[3] === 0x47 &&
    bytes[4] === 0x0d &&
    bytes[5] === 0x0a &&
    bytes[6] === 0x1a &&
    bytes[7] === 0x0a
  ) {
    return "image/png";
  }
  if (bytes.length >= 6) {
    const sig = String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]);
    if (sig === "GIF87a" || sig === "GIF89a") return "image/gif";
  }
  if (bytes.length >= 12) {
    const riff = String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3]);
    const webp = String.fromCharCode(bytes[8], bytes[9], bytes[10], bytes[11]);
    if (riff === "RIFF" && webp === "WEBP") return "image/webp";
  }
  if (bytes[0] === 0x42 && bytes[1] === 0x4d) return "image/bmp";
  if (
    bytes.length >= 4 &&
    ((bytes[0] === 0x49 && bytes[1] === 0x49 && bytes[2] === 0x2a && bytes[3] === 0x00) ||
      (bytes[0] === 0x4d && bytes[1] === 0x4d && bytes[2] === 0x00 && bytes[3] === 0x2a))
  ) {
    return "image/tiff";
  }
  // AVIF / HEIC (ftyp....avif/heic)
  if (bytes.length >= 12) {
    const box = String.fromCharCode(bytes[4], bytes[5], bytes[6], bytes[7]);
    if (box === "ftyp") {
      const brand = String.fromCharCode(bytes[8], bytes[9], bytes[10], bytes[11]).toLowerCase();
      if (brand.includes("avif") || brand === "avis") return "image/avif";
      if (brand.includes("heic") || brand.includes("heif") || brand === "mif1") return "image/heic";
    }
  }
  // SVG 文本头
  try {
    const head = new TextDecoder("utf-8", { fatal: false })
      .decode(bytes.slice(0, Math.min(bytes.length, 256)))
      .trimStart()
      .toLowerCase();
    if (head.startsWith("<svg") || head.startsWith("<?xml")) {
      if (head.includes("<svg")) return "image/svg+xml";
    }
  } catch {
    /* ignore */
  }
  return null;
}

export function sniffImageMimeFromB64(b64?: string | null): string | null {
  if (!b64) return null;
  return sniffImageMimeFromBytes(b64ToBytes(b64, 64));
}
