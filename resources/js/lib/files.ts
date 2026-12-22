// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
/** The server has the same limits, in `messages.rs`. */
export const MAX_FILES = 4;
const MAX_BYTES = 10 * 1024 * 1024;

const MAX_EDGE = 1600;
const HEAVY_BYTES = 3 * 1024 * 1024;
const QUALITY = 0.8;

/** Types every browser can show, and the only ones the server sends back as images. */
const IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];

export interface Picked {
    id: number;
    file: File;
    /** A local address to preview an image from. */
    preview?: string;
}

/** Which files can still be added, and why the others can't. */
export function choose(files: File[], already: number): { files: File[]; problem?: string } {
    const small = files.filter((file) => file.size <= MAX_BYTES);
    const chosen = small.slice(0, Math.max(0, MAX_FILES - already));

    if (small.length < files.length) {
        return { files: chosen, problem: 'Each file can be up to 10 MB.' };
    }

    return chosen.length < small.length
        ? { files: chosen, problem: `Send at most ${MAX_FILES} files at a time.` }
        : { files: chosen };
}

let picked = 0;

export function pick(file: File): Picked {
    const preview = IMAGE_TYPES.includes(file.type) ? { preview: URL.createObjectURL(file) } : {};

    picked += 1;

    return { id: picked, file, ...preview };
}

export function release({ preview }: Picked): void {
    if (preview) {
        URL.revokeObjectURL(preview);
    }
}

export function fileSize(bytes: number): string {
    const units = ['B', 'KB', 'MB', 'GB'];
    let size = bytes;
    let unit = 0;

    while (size >= 1024 && unit < units.length - 1) {
        size /= 1024;
        unit += 1;
    }

    return `${Number(size.toFixed(size < 10 ? 1 : 0))} ${units[unit]}`;
}

/** Make a large photo small enough for a model to look at. Anything it can't read stays as it is. */
export async function shrink(file: File): Promise<File> {
    // A canvas keeps only one frame, so formats that may move are left alone...
    if (file.type !== 'image/jpeg' && (file.type !== 'image/png' || (await isAnimatedPng(file)))) {
        return file;
    }

    let image: ImageBitmap | undefined;

    try {
        image = await createImageBitmap(file);

        const scale = Math.min(1, MAX_EDGE / Math.max(image.width, image.height));

        if (scale === 1 && file.size < HEAVY_BYTES) {
            return file;
        }

        const canvas = document.createElement('canvas');
        canvas.width = Math.max(1, Math.round(image.width * scale));
        canvas.height = Math.max(1, Math.round(image.height * scale));
        canvas.getContext('2d')?.drawImage(image, 0, 0, canvas.width, canvas.height);

        const blob = await new Promise<Blob | null>((resolve) => {
            canvas.toBlob(resolve, file.type, QUALITY);
        });

        // A browser that can't write this type writes a PNG instead...
        return blob && blob.type === file.type && blob.size < file.size
            ? new File([blob], file.name, { type: file.type, lastModified: file.lastModified })
            : file;
    } catch {
        return file;
    } finally {
        image?.close();
    }
}

/** An animated PNG says so in a chunk that comes before the picture. */
export async function isAnimatedPng(file: File): Promise<boolean> {
    const start = new TextDecoder('latin1').decode(await file.slice(0, 64 * 1024).arrayBuffer());
    const control = start.indexOf('acTL');
    const picture = start.indexOf('IDAT');

    return control !== -1 && (picture === -1 || control < picture);
}

export function fileCount(count: number): string {
    return count === 1 ? '1 file' : `${count} files`;
}
