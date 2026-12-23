import { router, usePage } from '@inertiajs/react';
import { HistoryIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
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
    pageId: number;
    versions: Version[];
    shown: number;
    newest: number;
}

export default function VersionsMenu({ pageId, versions, shown, newest }: Props) {
    const { timezone } = usePage<SharedProps>().props;

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label="Versions"
                        className="text-muted-foreground"
                    />
                }
            >
                <HistoryIcon />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="max-h-80 w-64 overflow-y-auto">
                <DropdownMenuRadioGroup
                    value={String(shown)}
                    onValueChange={(number: string) =>
                        router.get(
                            `/pages/${pageId}`,
                            Number(number) === newest ? {} : { revision: number },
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
