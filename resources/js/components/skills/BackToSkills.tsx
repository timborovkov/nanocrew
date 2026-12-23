import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';

interface Props {
    href?: string;
    label?: string;
}

export default function BackToSkills({ href = '/settings/skills', label = 'Skills' }: Props) {
    return (
        <Link
            href={href}
            className="inline-flex max-w-full items-center gap-1 text-body-sm text-muted-foreground hover:text-foreground"
        >
            <ChevronLeftIcon className="size-4 shrink-0" />
            <span className="truncate">{label}</span>
        </Link>
    );
}
