import { router } from '@inertiajs/react';
import type { VisitOptions } from '@inertiajs/core';
import { FileIcon, FolderIcon, UploadIcon } from 'lucide-react';
import { useRef } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import FilePreview from '@/components/computer/FilePreview';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { fileSize } from '@/lib/files';
import type { Computer, FileEntry, Nano } from '@/lib/types';
import { crumbs, fileUrl, joinPath } from '@/lib/workspace';

/** What's open: a folder, or a file in it. */
export type Place = { folder: string; file?: string };

interface Props {
    nano: Nano;
    computer: Computer;
    place: Place;
    busy: boolean;
    readOnly: boolean;
    visit: VisitOptions;
    onOpen: (place: Place) => void;
    onUpload: (files: File[]) => void;
}

export default function FileBrowser({
    nano,
    computer,
    place,
    busy,
    readOnly,
    visit,
    onOpen,
    onUpload,
}: Props) {
    const { folder, file } = place;

    /** Delete something, then show the folder it was in. */
    function remove(path: string) {
        router.delete(fileUrl(nano.id, path), {
            ...visit,
            onSuccess: () => onOpen({ folder: path.split('/').slice(0, -1).join('/') }),
        });
    }

    return (
        <section aria-label="Files" className="space-y-3">
            <div className="flex items-center gap-2">
                <Breadcrumbs path={file ?? folder} onOpen={(path) => onOpen({ folder: path })} />
                {!file && !readOnly && <Upload disabled={busy} onChoose={onUpload} />}
            </div>
            {computer.error && computer.folder === folder && (
                <p className="text-body text-muted-foreground">{computer.error}</p>
            )}
            {file ? (
                <FilePreview
                    key={file}
                    nano={nano}
                    path={file}
                    preview={computer.preview?.path === file ? computer.preview : null}
                    disabled={busy}
                    onRemove={readOnly ? undefined : () => remove(file)}
                />
            ) : (
                <Listing
                    // What's on screen may still be the folder they just left...
                    computer={computer.folder === folder ? computer : null}
                    onOpen={(entry) => {
                        const path = joinPath(folder, entry.name);

                        onOpen(entry.kind === 'folder' ? { folder: path } : { folder, file: path });
                    }}
                />
            )}
            {!file && folder !== '' && !readOnly && (
                <ConfirmButton
                    label="Delete folder"
                    title={`Delete ${folder.split('/').pop()}?`}
                    action="Delete folder"
                    size="sm"
                    disabled={busy}
                    onConfirm={() => remove(folder)}
                >
                    This deletes the folder and everything in it. It can’t be undone.
                </ConfirmButton>
            )}
        </section>
    );
}

function Breadcrumbs({ path, onOpen }: { path: string; onOpen: (path: string) => void }) {
    const all = crumbs(path);

    return (
        <nav aria-label="Folder" className="min-w-0 flex-1">
            <ol className="flex flex-wrap items-center text-body">
                {all.map((crumb, index) => (
                    <li key={crumb.path} className="flex min-w-0 items-center">
                        {index > 0 && (
                            <span aria-hidden className="px-1 text-faint-foreground">
                                /
                            </span>
                        )}
                        {index === all.length - 1 ? (
                            <span aria-current="page" className="font-medium break-all">
                                {crumb.name}
                            </span>
                        ) : (
                            <button
                                type="button"
                                className="inline-flex items-center rounded-sm break-all text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 pointer-coarse:min-h-10"
                                onClick={() => onOpen(crumb.path)}
                            >
                                {crumb.name}
                            </button>
                        )}
                    </li>
                ))}
            </ol>
        </nav>
    );
}

function Upload({ disabled, onChoose }: { disabled: boolean; onChoose: (files: File[]) => void }) {
    const input = useRef<HTMLInputElement>(null);

    return (
        <>
            <input
                ref={input}
                type="file"
                multiple
                aria-label="Upload files"
                className="hidden"
                onChange={(event) => {
                    onChoose([...(event.target.files ?? [])]);
                    // Choosing the same file again should count as a change...
                    event.target.value = '';
                }}
            />
            <Button
                variant="secondary"
                size="sm"
                disabled={disabled}
                onClick={() => input.current?.click()}
            >
                <UploadIcon />
                Upload
            </Button>
        </>
    );
}

function Listing({
    computer,
    onOpen,
}: {
    computer: Computer | null;
    onOpen: (entry: FileEntry) => void;
}) {
    if (computer?.error) {
        return null;
    }

    if (!computer?.files) {
        return (
            <div className="flex justify-center p-8">
                <Spinner aria-label="Loading" />
            </div>
        );
    }

    const { entries, truncated } = computer.files;

    if (entries.length === 0) {
        return (
            <p className="rounded-xl border border-dashed p-6 text-center text-body text-muted-foreground">
                Nothing in here yet.
            </p>
        );
    }

    return (
        <>
            <ul className="divide-y overflow-hidden rounded-xl border bg-card">
                {entries.map((entry) => (
                    <li key={entry.name}>
                        <button
                            type="button"
                            disabled={entry.kind === 'other'}
                            className="flex w-full items-center gap-3 px-3 py-2 text-left text-body outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset disabled:pointer-events-none disabled:text-muted-foreground pointer-coarse:min-h-10"
                            onClick={() => onOpen(entry)}
                        >
                            {entry.kind === 'folder' ? (
                                <FolderIcon
                                    aria-label="Folder"
                                    className="size-4 shrink-0 text-muted-foreground"
                                />
                            ) : (
                                <FileIcon
                                    aria-hidden
                                    className="size-4 shrink-0 text-muted-foreground"
                                />
                            )}
                            <span className="min-w-0 flex-1 truncate">{entry.name}</span>
                            {entry.kind === 'file' && (
                                <span className="shrink-0 text-label text-muted-foreground">
                                    {fileSize(entry.size)}
                                </span>
                            )}
                        </button>
                    </li>
                ))}
            </ul>
            {truncated && (
                <p className="text-label text-muted-foreground">
                    Only the first {entries.length} are shown.
                </p>
            )}
        </>
    );
}
