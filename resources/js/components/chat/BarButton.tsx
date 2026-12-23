import type { LucideIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props {
    id?: string;
    icon: LucideIcon;
    label: string;
    isOpen: boolean;
    className?: string;
    onClick: () => void;
}

/** A button in the bar on top of a chat, for something that opens beside it. */
export default function BarButton({ id, icon: Icon, label, isOpen, className, onClick }: Props) {
    return (
        <Button
            id={id}
            variant="ghost"
            size="icon"
            aria-label={label}
            aria-pressed={isOpen}
            className={cn(
                'text-muted-foreground aria-pressed:bg-accent aria-pressed:text-foreground pointer-coarse:size-11',
                className,
            )}
            onClick={onClick}
        >
            <Icon />
        </Button>
    );
}
