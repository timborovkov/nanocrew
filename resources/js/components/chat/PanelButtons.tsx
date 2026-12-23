import { EllipsisIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';

import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuCheckboxItem,
    DropdownMenuContent,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { cn } from '@/lib/utils';
import { PANELS } from '@/panels';

/** The panels that always have a button of their own. */
const ALWAYS_SHOWN = 2;

const MORE = PANELS.slice(ALWAYS_SHOWN);

const BUTTON =
    'text-muted-foreground aria-pressed:bg-accent aria-pressed:text-foreground pointer-coarse:size-11';

const buttonId = (panel: string) => `open-${panel}`;

interface Props {
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

/** What opens beside a chat. Where the bar is narrow, the last ones are in a menu. */
export default function PanelButtons({ openPanel, onOpenPanel }: Props) {
    const more = useRef<HTMLButtonElement>(null);
    const lastPanel = useRef(openPanel);
    const toggle = (id: string) => onOpenPanel(id === openPanel ? null : id);

    // The bar gets wider when a panel closes, so what opened it may be hidden by now...
    useEffect(() => {
        const closed = openPanel ? null : lastPanel.current;
        lastPanel.current = openPanel;

        if (closed) {
            const button = document.getElementById(buttonId(closed));
            (button?.checkVisibility() ? button : more.current)?.focus();
        }
    }, [openPanel]);

    return (
        <div className="-mr-2 flex shrink-0 gap-1">
            {PANELS.map(({ id, label, icon: Icon }, index) => (
                <Button
                    key={id}
                    id={buttonId(id)}
                    variant="ghost"
                    size="icon"
                    aria-label={label}
                    aria-pressed={id === openPanel}
                    className={cn(BUTTON, index >= ALWAYS_SHOWN && '@max-md/header:hidden')}
                    onClick={() => toggle(id)}
                >
                    <Icon />
                </Button>
            ))}
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={
                        <Button
                            ref={more}
                            variant="ghost"
                            size="icon"
                            aria-label="More"
                            className={cn(
                                BUTTON,
                                '@md/header:hidden',
                                MORE.some(({ id }) => id === openPanel) &&
                                    'bg-accent text-foreground',
                            )}
                        />
                    }
                >
                    <EllipsisIcon />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-44">
                    {MORE.map(({ id, label, icon: Icon }) => (
                        <DropdownMenuCheckboxItem
                            key={id}
                            closeOnClick
                            checked={id === openPanel}
                            className="pointer-coarse:min-h-11"
                            onCheckedChange={() => toggle(id)}
                        >
                            <Icon /> {label}
                        </DropdownMenuCheckboxItem>
                    ))}
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}
