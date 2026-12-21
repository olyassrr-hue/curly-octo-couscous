// Shrinks big photos before they are uploaded, so a 12-megapixel camera shot
// becomes a few hundred kilobytes. This keeps phones from running out of
// memory when they show a room full of pictures.

const MAX_SIDE = 1600;
const JPEG_QUALITY = 0.82;
/** A picture at or below this size and dimension is sent untouched. */
const KEEP_BELOW_BYTES = 1_500_000;
const SHRINKABLE = ["image/jpeg", "image/png", "image/webp", "image/heic", "image/heif"];

interface Decoded {
  width: number;
  height: number;
  source: CanvasImageSource;
  release: () => void;
}

async function decode(file: File): Promise<Decoded> {
  if (typeof createImageBitmap === "function") {
    try {
      const bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
      return {
        width: bitmap.width,
        height: bitmap.height,
        source: bitmap,
        release: () => bitmap.close(),
      };
    } catch {
      /* fall back to an <img> element */
    }
  }
  const url = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.decoding = "async";
    image.src = url;
    await image.decode();
    return {
      width: image.naturalWidth,
      height: image.naturalHeight,
      source: image,
      release: () => URL.revokeObjectURL(url),
    };
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }
}

/**
 * Returns a smaller JPEG copy of a photo when that helps, or the original
 * file when the type is not shrinkable (GIF, SVG, video, ...), when it is
 * already small, or when anything goes wrong. It never throws.
 */
export async function prepareImage(file: File): Promise<File> {
  if (!SHRINKABLE.includes(file.type.toLowerCase())) return file;
  let decoded: Decoded | null = null;
  try {
    decoded = await decode(file);
    const { width, height } = decoded;
    if (width < 1 || height < 1) return file;
    const scale = Math.min(1, MAX_SIDE / Math.max(width, height));
    if (scale === 1 && file.size <= KEEP_BELOW_BYTES) return file;

    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    const context = canvas.getContext("2d");
    if (!context) return file;
    // JPEG has no transparency: paint white first so PNG cut-outs stay readable.
    context.fillStyle = "#ffffff";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(decoded.source, 0, 0, canvas.width, canvas.height);

    const blob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob(resolve, "image/jpeg", JPEG_QUALITY),
    );
    canvas.width = 0;
    canvas.height = 0;
    if (!blob || blob.size === 0) return file;
    if (scale === 1 && blob.size >= file.size) return file;
    const base = file.name.replace(/\.[^.]+$/, "") || "photo";
    return new File([blob], `${base}.jpg`, { type: "image/jpeg" });
  } catch {
    return file;
  } finally {
    decoded?.release();
  }
}
