import { logoOf } from '@/lib/appLogos';
import { reveal } from '@/lib/reveal';
import { cn } from '@/lib/utils';

interface Props {
    /** The ID of the app, if it's one from our list. */
    app?: string | null;
    name: string;
    className?: string;
}

/** A service's logo beside its name, or the first letter of that. */
export default function AppLogo({ app, name, className = 'size-9' }: Props) {
    const logo = logoOf(app);

    return (
        <span
            aria-hidden="true"
            className={cn(
                'app-logo grid shrink-0 place-items-center rounded-[28%] border font-semibold',
                logo ? 'bg-logo-tile' : 'bg-muted text-muted-foreground',
                className,
            )}
        >
            {logo ? (
                <img src={logo} alt="" className="size-3/5" />
            ) : (
                (/[\p{L}\p{N}]/u.exec(reveal(name))?.[0]?.toUpperCase() ?? '?')
            )}
        </span>
    );
}
