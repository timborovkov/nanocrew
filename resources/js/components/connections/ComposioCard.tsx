import AppLogo from '@/components/connections/AppLogo';
import { Button } from '@/components/ui/button';

/** A few that everyone knows, by what Composio calls them. */
const EXAMPLES = ['gmail', 'slack', 'googledrive', 'notion', 'outlook', 'hubspot', 'salesforce'];

interface Props {
    /** Whether this person can connect apps with it already. */
    on: boolean;
    onOpen: () => void;
}

/** The quickest way to connect most apps, above all the others. */
export default function ComposioCard({ on, onOpen }: Props) {
    return (
        <section
            aria-labelledby="composio-card"
            className="mb-8 flex flex-col gap-4 rounded-xl border p-4 @2xl/settings:flex-row @2xl/settings:items-center @2xl/settings:gap-6"
        >
            <div className="min-w-0 flex-1">
                <h3 id="composio-card" className="text-body font-medium">
                    Hundreds more with Composio
                </h3>
                <p className="mt-0.5 text-body-sm text-muted-foreground">
                    Pick an app and sign in.
                    {!on && ' You turn Composio on once, with a key from there.'} Composio is a
                    company in between, and sees what your nanos send and get.
                </p>
            </div>
            {/* Between the two layouts there's only room for the words... */}
            <div
                aria-hidden="true"
                className="flex shrink-0 gap-1.5 @2xl/settings:@max-3xl/settings:hidden"
            >
                {EXAMPLES.map((app) => (
                    <AppLogo key={app} app={app} name={app} className="size-8" />
                ))}
            </div>
            <Button
                id="open-composio"
                className="shrink-0 @max-2xl/settings:self-start"
                onClick={onOpen}
            >
                {on ? 'Browse apps' : 'Set up Composio'}
            </Button>
        </section>
    );
}
