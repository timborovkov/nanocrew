import { usePage } from '@inertiajs/react';
import { useId } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import type { Access } from '@/lib/connections';
import type { Pickable, SharedProps } from '@/lib/types';

interface Props {
    access: Access;
    onChange: (access: Access) => void;
}

/** Picks all nanos, also later ones, or some of them. */
export default function NanoChoice({ access, onChange }: Props) {
    const { nanos, spaces } = usePage<SharedProps & { nanos: Pickable[] }>().props;
    const id = useId();
    const chosen = access.all_nanos ? nanos.map((nano) => nano.id) : access.nano_ids;
    const isChosen = new Set(chosen);

    return (
        <div className="space-y-3">
            <div className="flex items-center justify-between gap-4 rounded-xl border px-4 py-3">
                <Label htmlFor={id}>All your nanos</Label>
                <Switch
                    id={id}
                    checked={access.all_nanos}
                    onCheckedChange={(checked) => onChange({ ...access, all_nanos: checked })}
                />
            </div>
            <ul className="max-h-60 space-y-3 overflow-y-auto px-4 py-1 pointer-coarse:space-y-0">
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
                {nanos.length === 0 && (
                    <li className="text-body text-muted-foreground">You have no nanos yet.</li>
                )}
            </ul>
        </div>
    );
}
