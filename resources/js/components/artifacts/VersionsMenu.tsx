import { router, usePage } from '@inertiajs/react';
import { ChevronDownIcon } from 'lucide-react';

import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { Version } from '@/lib/pages';
import { dateAndTime } from '@/lib/time';
import type { SharedProps } from '@/lib/types';

interface Props {
    versions: Version[];
    shown: number;
    newest: number;
    /** Where a version is, or the newest one. */
    address: (revision?: number) => string;
}

/** Says which version is on screen, and opens the others. */
export default function VersionsMenu({ versions, shown, newest, address }: Props) {
    const { timezone } = usePage<SharedProps>().props;

    if (versions.length < 2) {
        return <>Version {shown}</>;
    }

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <button
                        type="button"
                        aria-label={`Version ${shown}, choose another`}
                        className="relative flex items-center gap-0.5 rounded-sm outline-none after:absolute after:-inset-x-1 after:-inset-y-1.5 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring aria-expanded:text-foreground pointer-coarse:after:-inset-y-3"
                    />
                }
            >
                Version {shown} <ChevronDownIcon aria-hidden="true" className="size-3" />
            </DropdownMenuTrigger>
            <DropdownMenuContent className="max-h-80 w-64 overflow-y-auto">
                <DropdownMenuRadioGroup
                    value={String(shown)}
                    onValueChange={(number: string) =>
                        router.get(
                            address(Number(number) === newest ? undefined : Number(number)),
                            {},
                            { preserveState: true },
                        )
                    }
                >
                    {versions.map(({ number, restored_from: from, saved_at: at }) => (
                        <DropdownMenuRadioItem key={number} value={String(number)} closeOnClick>
                            <span>
                                Version {number}
                                {number === newest && ', the newest'}
                                <span className="block text-label text-muted-foreground">
                                    {dateAndTime(at, timezone)}
                                    {from !== null && ` · Version ${from} again`}
                                </span>
                            </span>
                        </DropdownMenuRadioItem>
                    ))}
                </DropdownMenuRadioGroup>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
