import { Head, router } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import Intro from '@/components/settings/Intro';
import ConfirmButton from '@/components/ConfirmButton';
import CardList from '@/components/keychain/CardList';
import LoginDialog from '@/components/keychain/LoginDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { siteName, whoMayUse } from '@/lib/keychain';
import type { SavedLogin } from '@/lib/keychain';
import type { SavedCard } from '@/lib/payments';
import { ifOffline } from '@/lib/saves';
import type { Pickable } from '@/lib/types';

interface Props {
    logins: SavedLogin[];
    paymentCards: SavedCard[];
    nanos: Pickable[];
}

export default function Keychain({ logins, paymentCards, nanos }: Props) {
    const [open, setOpen] = useState<SavedLogin | 'new'>();
    const [problem, setProblem] = useState<string>();

    return (
        <>
            <Head title="Keychain" />
            <Intro>
                <p>
                    Logins for websites, so your nanos can sign in with their browser. A nano sees
                    the site and the username, and never the password. When it needs one that isn’t
                    here, it asks for it in the chat. For a CAPTCHA, or a code from your phone, it
                    asks you to use its browser.
                </p>
                <p>
                    Once a nano is signed in, it stays signed in. In a shared space, everyone who
                    uses the nano can then have it do things in that account.
                </p>
            </Intro>
            <Problem text={problem} className="mb-4" />
            {logins.length > 0 && (
                <ul className="mb-4 divide-y overflow-hidden rounded-xl border">
                    {logins.map((login) => (
                        <LoginRow
                            key={login.id}
                            login={login}
                            nanos={nanos}
                            onChange={() => setOpen(login)}
                            onProblem={setProblem}
                        />
                    ))}
                </ul>
            )}
            <Button onClick={() => setOpen('new')}>
                <PlusIcon /> New login
            </Button>
            <CardList cards={paymentCards} nanos={nanos} />
            {open && (
                <LoginDialog
                    login={open === 'new' ? undefined : open}
                    onClose={() => setOpen(undefined)}
                />
            )}
        </>
    );
}

interface RowProps {
    login: SavedLogin;
    nanos: Pickable[];
    onChange: () => void;
    onProblem: (problem: string | undefined) => void;
}

function LoginRow({ login, nanos, onChange, onProblem }: RowProps) {
    const name = siteName(login.site);

    function remove() {
        onProblem(undefined);
        router.delete(`/settings/keychain/${login.id}`, {
            preserveScroll: true,
            ...ifOffline(onProblem),
        });
    }

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
            <div className="min-w-48 flex-1">
                <p className="text-body font-medium wrap-anywhere">{name}</p>
                <p className="text-body-sm wrap-anywhere">
                    {[login.username, login.has_code_key && 'with codes']
                        .filter(Boolean)
                        .join(', ')}
                </p>
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    {whoMayUse(login, nanos)}
                </p>
            </div>
            <div className="flex gap-2">
                <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Change the login for ${name}`}
                    onClick={onChange}
                >
                    Change
                </Button>
                <ConfirmButton
                    label="Delete"
                    size="sm"
                    title={`Delete the login for ${name}?`}
                    action="Delete"
                    onConfirm={remove}
                >
                    Nanos can’t sign in with it any more. Where one is signed in already, it stays
                    signed in until you sign it out in its browser.
                </ConfirmButton>
            </div>
        </li>
    );
}
