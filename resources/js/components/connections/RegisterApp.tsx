import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Choice from '@/components/Choice';
import RegisteredFields from '@/components/connections/RegisteredFields';
import RegisterGuide from '@/components/connections/RegisterGuide';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { isForSeveral, redirectProblem } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';
import type { SharedProps } from '@/lib/types';

const WHOSE = [
    { value: 'everyone', label: 'Everyone on this server' },
    { value: 'me', label: 'Only me' },
] as const;

const ACCOUNTS = [
    { value: 'one', label: 'Only one' },
    { value: 'several', label: 'More than one' },
] as const;

type Whose = (typeof WHOSE)[number]['value'];
type Accounts = (typeof ACCOUNTS)[number]['value'];

/** An install with several people wants one app for all of them. */
function whoseFirst(mayShare: boolean): Whose {
    return mayShare ? 'everyone' : 'me';
}

interface Props {
    registrar: Registrar;
    redirectAddress: string;
    /** Whether nobody else has an account here. */
    isAlone: boolean;
    onCancel?: () => void;
}

/** Registers an app with a company that lets in no others, which only has to happen once. */
export default function RegisterApp({ registrar, redirectAddress, isAlone, onCancel }: Props) {
    const { runsInstall } = usePage<SharedProps>().props;
    const mayShare = runsInstall && !isAlone;
    const { data, setData, transform, post, processing, errors } = useForm({
        whose: whoseFirst(mayShare),
        accounts: 'one' as Accounts,
        client_id: '',
        client_secret: '',
    });
    const { id, name } = registrar;
    const forEveryone = data.whose === 'everyone';

    function submit(event: FormEvent) {
        event.preventDefault();
        transform(({ client_id, client_secret }) => ({
            registrar: id,
            client_id,
            client_secret,
            for_everyone: forEveryone,
        }));
        post('/settings/registered-apps', { preserveScroll: true, preserveState: true });
    }

    return (
        <form onSubmit={submit} className="w-full space-y-4">
            <p className="text-body-sm text-muted-foreground">
                {name} only lets in apps that someone registered there. You do this once, and from
                then on it’s only a sign-in{isForSeveral(registrar) && ', also for its other apps'}.
                {!runsInstall && ' Whoever runs this server can also do it once for everyone.'}
            </p>
            {mayShare && (
                <Field label="Who will sign in with it">
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.whose}
                            options={WHOSE}
                            onChange={(value) => setData('whose', value)}
                        />
                    )}
                </Field>
            )}
            {id === 'google' && !forEveryone && (
                <Field label="How many Google accounts will you connect">
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.accounts}
                            options={ACCOUNTS}
                            onChange={(value) => setData('accounts', value)}
                        />
                    )}
                </Field>
            )}
            <Problem text={redirectProblem(registrar, redirectAddress) ?? undefined} />
            <RegisterGuide
                registrar={registrar}
                redirectAddress={redirectAddress}
                several={forEveryone || data.accounts === 'several'}
            />
            <RegisteredFields
                clientId={data.client_id}
                clientSecret={data.client_secret}
                errors={errors}
                onChange={(field, value) => setData(field, value)}
            />
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : 'Save'}
                </Button>
                {onCancel && (
                    <Button type="button" variant="ghost" onClick={onCancel}>
                        Cancel
                    </Button>
                )}
            </div>
        </form>
    );
}
