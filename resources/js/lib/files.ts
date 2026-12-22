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

export function fileSize(bytes: number): string {
    const units = ['B', 'KB', 'MB', 'GB'];
    let size = bytes;
    let unit = 0;

    while (size >= 1024 && unit < units.length - 1) {
        size /= 1024;
        unit += 1;
    }

    return `${size.toFixed(unit === 0 || size >= 10 ? 0 : 1)} ${units[unit]}`;
}

/** Whether to try showing a file as an image. The server checks what it really is. */
export function looksLikeImage(path: string): boolean {
    return /\.(png|jpe?g|gif|webp)$/i.test(path);
}

export function fileUrl(nanoId: number, path: string, action = ''): string {
    return `/nanos/${nanoId}/files${action}?path=${encodeURIComponent(path)}`;
}
