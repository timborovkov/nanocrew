import { Link } from '@inertiajs/react';
import { PlugIcon } from 'lucide-react';

import ChatCard from '@/components/chat/ChatCard';
import ToolLine from '@/components/chat/ToolLine';
import AppLogo from '@/components/connections/AppLogo';
import { Button } from '@/components/ui/button';
import { logoOf } from '@/lib/appLogos';
import { connectAddress, connectionTo } from '@/lib/offers';
import type { Offer } from '@/lib/offers';
import { reveal } from '@/lib/reveal';
import type { Service } from '@/lib/types';

interface Props {
    nanoId: number;
    offer: Offer;
    services: Service[];
}

/** An app the nano would like to use. Only its owner can connect it, on the page this leads to. */
export default function OfferCard({ nanoId, offer, services }: Props) {
    const { app, address, managed } = offer;
    const connection = connectionTo(offer, services);

    if (connection) {
        const name = reveal(connection.name);

        return (
            <ToolLine
                icon={PlugIcon}
                logo={logoOf(connection.app)}
                title={`${name} is connected`}
                status={
                    <Link
                        href={`/settings/connections/${connection.id}`}
                        aria-label={`Open ${name}`}
                        className="rounded-sm text-link underline underline-offset-3 outline-none hover:decoration-2 focus-visible:ring-2 focus-visible:ring-ring"
                    >
                        Open
                    </Link>
                }
            />
        );
    }

    return (
        <ChatCard
            label={`Connect ${offer.name}`}
            title={`Connect ${offer.name}`}
            logo={<AppLogo app={offer.app} name={offer.name} />}
            actions={
                <>
                    <Button
                        nativeButton={false}
                        render={
                            <Link
                                href={connectAddress(app, managed ? 'composio' : 'add', nanoId)}
                            />
                        }
                        aria-label={`Connect ${offer.name}`}
                    >
                        Connect
                    </Button>
                    {managed && address && (
                        <Button
                            variant="secondary"
                            nativeButton={false}
                            render={<Link href={connectAddress(app, 'add', nanoId)} />}
                        >
                            Connect directly
                        </Button>
                    )}
                </>
            }
        >
            {managed ? (
                <>
                    <p>
                        You sign in to the app yourself. Composio keeps that sign-in and sees what
                        your nano sends and gets there.
                    </p>
                    {address && <p>Directly, it goes to {address} without Composio.</p>}
                </>
            ) : (
                <>
                    <p>At {address}</p>
                    <p>You sign in there yourself. Your nano never sees your password or key.</p>
                </>
            )}
        </ChatCard>
    );
}
