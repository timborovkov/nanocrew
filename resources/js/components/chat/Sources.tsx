import { reveal } from '@/lib/reveal';
import type { Source } from '@/lib/tools';

/** Pages on the web that someone can open to check for themselves. */
export default function Sources({ sources }: { sources: Source[] }) {
    return (
        <ul className="space-y-2">
            {sources.map(({ title, address, site, text }) => (
                <li key={address} className="min-w-0">
                    <a
                        href={address}
                        title={reveal(address)}
                        target="_blank"
                        rel="noreferrer noopener"
                        className="rounded-sm wrap-anywhere text-foreground underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                        <bdi>{title}</bdi>
                    </a>{' '}
                    <span className="wrap-anywhere">
                        <bdi>{site}</bdi>
                    </span>
                    {text && <p className="line-clamp-2 wrap-anywhere">{text}</p>}
                </li>
            ))}
        </ul>
    );
}
