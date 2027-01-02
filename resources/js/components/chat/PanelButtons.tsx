import { EllipsisIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';

import BarButton from '@/components/chat/BarButton';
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

const buttonId = (panel: string) => `open-${panel}`;

interface Props {
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
    /** What else the menu of a narrow bar has, above the panels. */
    actions?: ReactNode;
}

/** What opens beside a chat. Where the bar is narrow, the last ones are in a menu. */
export default function PanelButtons({ openPanel, onOpenPanel, actions }: Props) {
    const more = useRef<HTMLButtonElement>(null);
    const lastPanel = useRef(openPanel);
    const toggle = (id: string) => onOpenPanel(id === openPanel ? null : id);

    // The bar gets wider when a panel closes, so what opened it may be hidden by now...
    useEffect(() => {
        const closed = openPanel ? null : lastPanel.current;
        lastPanel.current = openPanel;

        if (PANELS.some(({ id }) => id === closed)) {
            const button = document.getElementById(buttonId(closed ?? ''));
            (button?.checkVisibility() ? button : more.current)?.focus();
        }
    }, [openPanel]);

    return (
        <>
            {PANELS.map(({ id, label, icon }, index) => (
                <BarButton
                    key={id}
                    id={buttonId(id)}
                    icon={icon}
                    label={label}
                    isOpen={id === openPanel}
                    className={index >= ALWAYS_SHOWN ? '@max-md/header:hidden' : undefined}
                    onClick={() => toggle(id)}
                />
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
                                'text-muted-foreground pointer-coarse:size-11 @md/header:hidden',
                                MORE.some(({ id }) => id === openPanel) &&
                                    'bg-accent text-foreground',
                            )}
                        />
                    }
                >
                    <EllipsisIcon />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-44">
                    {actions}
                    {MORE.map(({ id, label, icon: Icon }) => (
                        <DropdownMenuCheckboxItem
                            key={id}
                            closeOnClick
                            checked={id === openPanel}
                            className="md:pointer-coarse:min-h-11"
                            onCheckedChange={() => toggle(id)}
                        >
                            <Icon /> {label}
                        </DropdownMenuCheckboxItem>
                    ))}
                </DropdownMenuContent>
            </DropdownMenu>
        </>
    );
}
