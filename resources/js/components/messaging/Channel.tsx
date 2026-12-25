import { useId } from 'react';
import type { ReactNode } from 'react';

interface Props {
    name: string;
    about: string;
    isSetUp: boolean;
    managed: boolean;
    children: ReactNode;
}

/** One way to write to nanos from elsewhere. */
export default function Channel({ name, about, isSetUp, managed, children }: Props) {
    const id = useId();

    return (
        <section aria-labelledby={id} className="space-y-4">
            <div>
                <h2 id={id} className="mb-1 text-heading3 font-medium">
                    {name}
                </h2>
                <p className="text-body text-muted-foreground">{about}</p>
            </div>
            {!isSetUp && !managed && (
                <p className="text-body">
                    {name} isn’t set up yet. Whoever installed Nanocrew can do that here.
                </p>
            )}
            {children}
        </section>
    );
}
