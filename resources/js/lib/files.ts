import type { OpenedFile } from '@/lib/types';

/** The server has the same limits, in `messages.rs`. */
export const MAX_FILES = 4;
const MAX_BYTES = 10 * 1024 * 1024;

/** What a photo may measure along its longest side, and weigh, before it's made smaller. */
const LONGEST_SIDE = 1600;
const HEAVY = 3 * 1024 * 1024;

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

export function countFiles(count: number): string {
    return count === 1 ? '1 file' : `${count} files`;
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
    const isStill =
        file.type === 'image/jpeg' ||
        // Drawing it again would keep only the first frame...
        (file.type === 'image/png' && !(await isAnimatedPng(file)));

    return isStill ? redraw(file).catch(() => file) : file;
}

async function redraw(file: File): Promise<File> {
    const photo = await createImageBitmap(file);
    const size = fit(photo);

    if (size.width === photo.width && size.height === photo.height && file.size < HEAVY) {
        photo.close();

        return file;
    }

    const canvas = new OffscreenCanvas(size.width, size.height);
    canvas.getContext('2d')?.drawImage(photo, 0, 0, size.width, size.height);
    photo.close();

    const { name, type, lastModified } = file;
    const smaller = await canvas.convertToBlob({ type, quality: 0.8 });

    // A browser that can't write this type writes a PNG instead...
    return smaller.type === type && smaller.size < file.size
        ? new File([smaller], name, { type, lastModified })
        : file;
}

interface Size {
    width: number;
    height: number;
}

/** The same shape, with its longest side within the limit. */
export function fit({ width, height }: Size): Size {
    const times = Math.max(width, height) / LONGEST_SIDE;

    return times <= 1
        ? { width, height }
        : {
              width: Math.ceil(width / times),
              height: Math.ceil(height / times),
          };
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

/** Whether a text is code or a table, where a line that's too long goes on to the side and not below. */
export function hasLongLines(name: string): boolean {
    return !/(^|\.)(md|markdown|txt|text|log|readme|license|notice)$/i.test(name);
}

/** What someone should know isn't in sight of a file, if anything. */
export function whatIsMissing(
    {
        kind,
        pages,
        is_cut: isCut,
        has_more_pages: hasMorePages,
    }: Pick<OpenedFile, 'kind' | 'pages' | 'is_cut' | 'has_more_pages'>,
    asText: boolean,
): string | null {
    if (kind === 'pdf' && pages.length === 0) {
        return `This is ${isCut ? 'the start of the text' : 'only the text'} in the PDF. Download it to see its pages.`;
    }

    if (kind === 'pdf' && !asText) {
        return hasMorePages
            ? `These are the first ${pages.length} pages. Download the file to see the rest.`
            : null;
    }

    return isCut ? 'This is only the start. Download the file to see the rest.' : null;
}
