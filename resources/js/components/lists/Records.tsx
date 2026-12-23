import { router, usePage } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useRef, useState } from 'react';

import RecordBoard from '@/components/lists/RecordBoard';
import RecordForm from '@/components/lists/RecordForm';
import type { Actions } from '@/components/lists/RecordMenu';
import RecordTable from '@/components/lists/RecordTable';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { problemOf, readLooks, RECORD_PROPS } from '@/lib/records';
import type { ListRecord, ListView, Spot } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';

interface Props {
    view: ListView;
    /** Where on a page this is. A list's own page has none, because nothing is changed there. */
    spot?: Spot;
    /** The choice that a board has a column for each of. */
    board?: string | null;
    name?: string;
}

/** Fewer than this fit on the screen, so there's nothing to search. */
const SEARCH_FROM = 8;
const MORE = 100;
const MOST = 1000;

/** The records of a list, with everything people may do with them here. */
export default function Records({ view, spot, board, name }: Props) {
    const [open, setOpen] = useState<'new' | ListRecord>();
    const [deleted, setDeleted] = useState<ListRecord>();
    const [error, setError] = useState<string>();
    const { look, change } = useLook(view.block);
    const { fields, records, can, found, total, list } = view;
    const groupBy = fields.find(({ id }) => id === board);
    const options = {
        ...inBackground,
        only: RECORD_PROPS,
        ...orSay(setError),
        onStart: () => setError(undefined),
        onError: (errors: Record<string, string>) => {
            setError(problemOf(errors) ?? Object.values(errors)[0]);
            router.reload({ only: ['page', 'shown', 'views'] });
        },
    };

    const actions: Actions | undefined = spot && {
        fields,
        can,
        onEdit: setOpen,
        onSet: (record, field, value) =>
            router.patch(
                `/pages/${spot.page}/records/${record.id}`,
                {
                    revision: spot.revision,
                    block: spot.block,
                    version: record.version,
                    values: { [field.id]: value },
                },
                options,
            ),
        onDelete: (record) =>
            router.delete(`/pages/${spot.page}/records/${record.id}`, {
                ...options,
                data: { revision: spot.revision, block: spot.block, version: record.version },
                onSuccess: () => setDeleted(record),
            }),
    };

    return (
        <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2 empty:hidden print:hidden">
                {(total > SEARCH_FROM || look.find) && (
                    <Input
                        type="search"
                        aria-label={`Search ${name ?? reveal(list?.name ?? '')}`}
                        placeholder="Search"
                        className="max-w-64 flex-1"
                        defaultValue={look.find}
                        maxLength={200}
                        onChange={(event) => change({ find: event.target.value })}
                    />
                )}
                {can.includes('add') && (
                    <Button variant="secondary" className="ml-auto" onClick={() => setOpen('new')}>
                        <PlusIcon /> Add
                    </Button>
                )}
            </div>
            <Problem text={error} />
            {deleted && list && (
                <Deleted
                    record={deleted}
                    onUndo={() =>
                        router.post(
                            `/lists/${list.id}/records/${deleted.id}/restore`,
                            {},
                            { ...options, onSuccess: () => setDeleted(undefined) },
                        )
                    }
                />
            )}
            {groupBy ? (
                <RecordBoard records={records} groupBy={groupBy} actions={actions} view={view} />
            ) : (
                <RecordTable view={view} actions={actions} name={name} />
            )}
            {found === 0 && !groupBy && (
                <p className="rounded-xl border p-4 text-body text-muted-foreground">
                    {total === 0 ? 'Nothing here yet.' : 'Nothing matches.'}
                </p>
            )}
            <Rest
                shown={records.length}
                found={found}
                onMore={() => change({ most: records.length + MORE })}
            />
            {spot && (
                <RecordDialog
                    open={open}
                    view={view}
                    spot={spot}
                    onClose={() => setOpen(undefined)}
                />
            )}
        </div>
    );
}

function Deleted({ record, onUndo }: { record: ListRecord; onUndo: () => void }) {
    return (
        <p
            role="status"
            className="flex items-center gap-2 text-body text-muted-foreground print:hidden"
        >
            <span className="min-w-0 truncate">
                Deleted{record.title && ` “${reveal(record.title)}”`}.
            </span>
            <Button variant="secondary" size="sm" onClick={onUndo}>
                Undo
            </Button>
        </p>
    );
}

function Rest({ shown, found, onMore }: { shown: number; found: number; onMore: () => void }) {
    return (
        found > shown && (
            <div className="flex items-center gap-3 text-body-sm text-muted-foreground">
                <p>
                    {shown} of {found}
                </p>
                {shown < MOST && (
                    <Button variant="secondary" size="sm" className="print:hidden" onClick={onMore}>
                        Show more
                    </Button>
                )}
            </div>
        )
    );
}

interface RecordDialogProps {
    open: 'new' | ListRecord | undefined;
    view: ListView;
    spot: Spot;
    onClose: () => void;
}

function RecordDialog({ open, view, spot, onClose }: RecordDialogProps) {
    const title =
        typeof open === 'object'
            ? reveal(open.title) || 'Edit'
            : `Add to ${reveal(view.list?.name ?? '')}`;

    return (
        <Dialog open={open !== undefined} onOpenChange={onClose}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle className="break-words">{title}</DialogTitle>
                </DialogHeader>
                <RecordForm
                    spot={spot}
                    fields={view.fields}
                    record={latest(open, view.records)}
                    onDone={onClose}
                    onCancel={onClose}
                />
            </DialogContent>
        </Dialog>
    );
}

/** The one that's open, as it is now. If it's gone from here, saving it says why. */
function latest(open: 'new' | ListRecord | undefined, records: ListRecord[]) {
    return typeof open === 'object'
        ? (records.find(({ id }) => id === open.id) ?? open)
        : undefined;
}

/** What someone is looking for. It's in the address, so it stays when the page reloads. */
function useLook(block: number) {
    const { url } = usePage();
    const waiting = useRef<ReturnType<typeof setTimeout>>(undefined);
    const looks = readLooks(url);

    function change(next: { find?: string; most?: number }) {
        clearTimeout(waiting.current);
        waiting.current = setTimeout(
            () => {
                // The address may have changed while they typed...
                const now = readLooks(window.location.href);

                router.reload({
                    data: {
                        looks: JSON.stringify({ ...now, [block]: { ...now[block], ...next } }),
                    },
                    only: ['views', 'view'],
                    replace: true,
                });
            },
            next.find === undefined ? 0 : 250,
        );
    }

    return { look: looks[block] ?? {}, change };
}
