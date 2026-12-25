import { reveal } from '@/lib/reveal';

/** What something is called and when it was last changed, on top of it. */
export default function PageHeading({ title, savedAt }: { title: string; savedAt: string }) {
    return (
        <header className="space-y-1">
            <h1 dir="auto" className="text-heading1 font-semibold break-words">
                {reveal(title)}
            </h1>
            <p className="text-body-sm text-muted-foreground">
                Updated{' '}
                <time dateTime={savedAt}>
                    {new Date(savedAt).toLocaleString([], {
                        dateStyle: 'medium',
                        timeStyle: 'short',
                    })}
                </time>
            </p>
        </header>
    );
}
