import { Head } from '@inertiajs/react';

import PlaceRow from '@/components/places/PlaceRow';
import type { PlaceCard } from '@/lib/types';

interface Props {
    places: PlaceCard[];
    /** Whether the place was chosen on this page, rather than in the server's configuration. */
    chosenHere: boolean;
}

export default function Computers({ places, chosenHere }: Props) {
    const current = places.find(({ chosen }) => chosen);

    return (
        <section aria-labelledby="computers">
            <Head title="Computers" />
            <h2 id="computers" className="mb-1 text-heading3 font-medium">
                Where computers run
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                This counts for every nano on this install. Their files are on their computers, and
                don’t move along when you change it.{' '}
                {!chosenHere &&
                    'The server’s configuration decides now, until you choose a place here.'}
            </p>
            <ul className="space-y-3">
                {current &&
                    places.map((card) => (
                        <PlaceRow key={card.place} card={card} current={current} />
                    ))}
            </ul>
        </section>
    );
}
