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
        <section aria-labelledby="composio-card" className="mb-10 rounded-xl border bg-card p-4">
            <div className="flex items-center gap-3">
                <AppLogo app="composio" name="Composio" className="size-10" />
                <h3 id="composio-card" className="text-body-lg font-medium">
                    Connect almost any app with Composio
                </h3>
            </div>
            <p className="mt-3 text-body">
                Pick from hundreds of apps, sign in, and your nanos can use it.
                {!on && ' You turn Composio on once, with a key from there.'}
            </p>
            <div aria-hidden="true" className="mt-3 flex flex-wrap items-center gap-2">
                {EXAMPLES.map((app) => (
                    <AppLogo key={app} app={app} name={app} />
                ))}
                <span className="text-body-sm text-muted-foreground">and hundreds more</span>
            </div>
            <Button className="mt-4" onClick={onOpen}>
                {on ? 'Browse apps' : 'Set up Composio'}
            </Button>
            <p className="mt-3 text-body-sm text-muted-foreground">
                Composio is a company in between, and sees what your nanos send and get.
            </p>
        </section>
    );
}
