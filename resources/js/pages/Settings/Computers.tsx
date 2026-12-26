import { Head } from '@inertiajs/react';

import Intro from '@/components/settings/Intro';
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
        <>
            <Head title="Computers" />
            <Intro>
                Where nanos’ computers run. This counts for every nano on this install. Their files
                are on their computers, so bring them over after you change it.{' '}
                {!chosenHere &&
                    'The server’s configuration decides now, until you choose a place here.'}
            </Intro>
            <ul className="space-y-3">
                {current &&
                    places.map((card) => (
                        <PlaceRow key={card.place} card={card} current={current} />
                    ))}
            </ul>
        </>
    );
}
