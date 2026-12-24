import type { Chosen } from '@/lib/folders';

/** The most that one file may come to. The server takes far less. */
const MAX_BYTES = 10 * 1024 * 1024;
const BROKEN = 'This .zip is broken, or packed in a way that can’t be read here.';

/** What's in a .zip, as if someone had chosen the folder. A file is only unpacked once it's needed. */
export async function unzip(zip: Blob): Promise<Chosen[]> {
    // The list is at the end, behind it only a note of up to 65,535 characters...
    const tail = new DataView(await zip.slice(-65_557).arrayBuffer());
    let end = tail.byteLength - 22;

    while (end >= 0 && tail.getUint32(end, true) !== 0x06054b50) {
        end--;
    }

    if (end < 0) {
        throw new Error(BROKEN);
    }

    const [count, length, start] = [
        tail.getUint16(end + 10, true),
        tail.getUint32(end + 12, true),
        tail.getUint32(end + 16, true),
    ];
    const list = new DataView(await zip.slice(start, start + length).arrayBuffer());
    const files: Chosen[] = [];
    let at = 0;

    for (let number = 0; number < count; number++) {
        if (at + 46 > list.byteLength || list.getUint32(at, true) !== 0x02014b50) {
            throw new Error(BROKEN);
        }

        const nameLength = list.getUint16(at + 28, true);
        const entry = {
            isLocked: (list.getUint16(at + 8, true) & 1) === 1,
            method: list.getUint16(at + 10, true),
            packed: list.getUint32(at + 20, true),
            start: list.getUint32(at + 42, true),
        };
        const isLink = ((list.getUint32(at + 38, true) >>> 16) & 0o170000) === 0o120000;

        if (at + 46 + nameLength > list.byteLength) {
            throw new Error(BROKEN);
        }

        const path = new TextDecoder().decode(new Uint8Array(list.buffer, at + 46, nameLength));
        at += 46 + nameLength + list.getUint16(at + 30, true) + list.getUint16(at + 32, true);

        if (!path.endsWith('/')) {
            const name = path.replace(/^\.\//, '');
            files.push({ path: name, isLink, file: { arrayBuffer: () => unpack(zip, entry) } });
        }
    }

    return files;
}

interface Entry {
    isLocked: boolean;
    method: number;
    packed: number;
    start: number;
}

async function unpack(zip: Blob, { isLocked, method, packed, start }: Entry): Promise<ArrayBuffer> {
    const head = new DataView(await zip.slice(start, start + 30).arrayBuffer());

    if (isLocked || head.byteLength < 30 || head.getUint32(0, true) !== 0x04034b50) {
        throw new Error(BROKEN);
    }

    const from = start + 30 + head.getUint16(26, true) + head.getUint16(28, true);
    const contents = zip.slice(from, from + packed);

    if (method === 0) {
        return contents.arrayBuffer();
    }

    if (method !== 8) {
        throw new Error(BROKEN);
    }

    let size = 0;
    const limit = new TransformStream<Uint8Array<ArrayBuffer>, Uint8Array<ArrayBuffer>>({
        transform(part, stream) {
            size += part.byteLength;

            // Very little can turn into very much...
            if (size > MAX_BYTES) {
                stream.error(new Error(BROKEN));
            } else {
                stream.enqueue(part);
            }
        },
    });

    return new Response(
        contents.stream().pipeThrough(new DecompressionStream('deflate-raw')).pipeThrough(limit),
    ).arrayBuffer();
}
