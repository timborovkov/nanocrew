import { usePage } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import { useId, useState } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { pickedNanos } from '@/lib/connections';
import type { Access } from '@/lib/connections';
import type { Pickable, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    access: Access;
    onChange: (access: Access) => void;
}

/** Picks all nanos, also later ones, or some of them. The list stays folded until someone wants it. */
export default function NanoChoice({ access, onChange }: Props) {
    const { nanos } = usePage<SharedProps & { nanos: Pickable[] }>().props;
    const [open, setOpen] = useState(false);
    const id = useId();

    return (
        <div className="overflow-hidden rounded-xl border">
            <div className="flex items-center justify-between gap-4 px-4 py-3">
                <Label htmlFor={`${id}-all`}>All your nanos</Label>
                <Switch
                    id={`${id}-all`}
                    checked={access.all_nanos}
                    onCheckedChange={(checked) => {
                        onChange({ ...access, all_nanos: checked });
                        setOpen(!checked);
                    }}
                />
            </div>
            {nanos.length > 0 && (
                <button
                    type="button"
                    aria-expanded={open}
                    aria-controls={open ? `${id}-list` : undefined}
                    onClick={() => setOpen(!open)}
                    className="flex w-full items-center gap-2 border-t px-4 py-2 text-left text-body-sm text-muted-foreground outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset pointer-coarse:min-h-10"
                >
                    <span dir="auto" className="min-w-0 flex-1 truncate">
                        {pickedNanos(access, nanos)}
                    </span>
                    <ChevronRightIcon
                        aria-hidden="true"
                        className={cn('size-4 shrink-0', open && 'rotate-90')}
                    />
                </button>
            )}
            {open && <NanoList id={`${id}-list`} access={access} onChange={onChange} />}
        </div>
    );
}

function NanoList({ id, access, onChange }: Props & { id: string }) {
    const { nanos, spaces } = usePage<SharedProps & { nanos: Pickable[] }>().props;
    const chosen = access.all_nanos ? nanos.map((nano) => nano.id) : access.nano_ids;
    const isChosen = new Set(chosen);

    return (
        <ul
            id={id}
            className="max-h-60 space-y-3 overflow-y-auto border-t px-4 py-3 pointer-coarse:space-y-0 pointer-coarse:py-1"
        >
            {nanos.map((nano) => (
                <li key={nano.id}>
                    <Label className="gap-3 text-body font-normal pointer-coarse:min-h-10">
                        <Checkbox
                            checked={isChosen.has(nano.id)}
                            onCheckedChange={(checked) =>
                                onChange({
                                    all_nanos: false,
                                    nano_ids: checked
                                        ? [...chosen, nano.id]
                                        : chosen.filter((known) => known !== nano.id),
                                })
                            }
                        />
                        <span className="min-w-0 break-words">
                            {nano.name}
                            {spaces.length > 1 && (
                                <span className="text-muted-foreground">
                                    {' '}
                                    in {spaces.find(({ id }) => id === nano.space_id)?.name}
                                </span>
                            )}
                        </span>
                    </Label>
                </li>
            ))}
        </ul>
    );
}
