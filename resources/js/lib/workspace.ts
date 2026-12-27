import type { Computer } from '@/lib/types';

/** Join a folder and a name. The workspace itself is the empty path. */
export function joinPath(folder: string, name: string): string {
    return folder === '' ? name : `${folder}/${name}`;
}

/** The folders on the way to a path, the workspace first. */
export function crumbs(path: string): { name: string; path: string }[] {
    const parts = path.split('/').filter(Boolean);

    return [
        { name: 'workspace', path: '' },
        ...parts.map((name, index) => ({ name, path: parts.slice(0, index + 1).join('/') })),
    ];
}

/** Whether to try showing a file as an image. The server checks what it really is. */
export function looksLikeImage(path: string): boolean {
    return /\.(png|jpe?g|gif|webp)$/i.test(path);
}

/** Whether to try playing a file. The server checks what it really is. */
export function looksLikeVideo(path: string): boolean {
    return /\.(mp4|m4v|mov|webm)$/i.test(path);
}

export function fileUrl(nanoId: number, path: string, action = ''): string {
    return `/nanos/${nanoId}/files${action}?path=${encodeURIComponent(path)}`;
}

/** The server has the same limit, in `files.rs`. A message has its own, in `lib/files.ts`. */
const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;

/** Why files can't be uploaded. Asked first, because the server only answers once it's all sent. */
export function uploadProblem(files: { name: string; size: number }[]): string | undefined {
    const big = files.find(({ size }) => size > MAX_UPLOAD_BYTES);

    return big && `${big.name} is too big. You can upload files of up to 25 MB here.`;
}

export function isStarting({ state }: Computer): boolean {
    return state === 'starting' || state === 'downloading';
}
