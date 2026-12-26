import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { siteName, siteOf } from '@/lib/keychain';
import type { SavedLogin } from '@/lib/keychain';
import { ifOffline } from '@/lib/saves';

interface Props {
    /** Nothing for a new one. */
    login?: SavedLogin;
    onClose: () => void;
}

/** Adds a login, or changes a saved one. */
export default function LoginDialog({ login, onClose }: Props) {
    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>{login ? 'Change login' : 'New login'}</DialogTitle>
                    <DialogDescription>
                        It’s only typed on this site. You can’t look at the password here later.
                    </DialogDescription>
                </DialogHeader>
                <LoginForm login={login} onSaved={onClose} />
            </DialogContent>
        </Dialog>
    );
}

function LoginForm({ login, onSaved }: { login?: SavedLogin; onSaved: () => void }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, transform, post, put, processing, errors } = useForm({
        site: login ? siteName(login.site) : '',
        username: login?.username ?? '',
        password: '',
        code_key: '',
        without_codes: false,
        all_nanos: login?.all_nanos ?? false,
        nano_ids: login?.nano_ids ?? [],
        asks: login?.asks ?? true,
    });
    // What's saved is for the site it was entered for...
    const isMoved = login !== undefined && siteOf(data.site) !== login.site;
    const keepsCodes = login?.has_code_key === true && !isMoved && !data.without_codes;

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        transform((form) => ({
            ...form,
            password: form.password || null,
            code_key: form.code_key.trim() || null,
        }));

        const options = { preserveScroll: true, ...ifOffline(setOffline), onSuccess: onSaved };

        if (login) {
            put(`/settings/keychain/${login.id}`, options);
        } else {
            post('/settings/keychain', options);
        }
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field
                label="Site"
                hint="Where you type the password. Some sites have an address of their own for that."
                error={errors.site}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.site}
                        inputMode="url"
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        placeholder="example.com"
                        maxLength={2000}
                        required
                        onChange={(event) => setData('site', event.target.value)}
                    />
                )}
            </Field>
            <Field label="Username or email" error={errors.username}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.username}
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        maxLength={500}
                        onChange={(event) => setData('username', event.target.value)}
                    />
                )}
            </Field>
            <SecretField
                label="Password"
                value={data.password}
                error={errors.password}
                hint={isMoved ? 'Enter it again, because it’s for another site now.' : undefined}
                saved={login !== undefined && !isMoved}
                required={!login || isMoved}
                maxLength={1000}
                onChange={(password) => setData('password', password)}
            />
            <SecretField
                label="Key for codes (if it asks for them)"
                value={data.code_key}
                error={errors.code_key}
                hint="The setup key the site shows for an authenticator app, not one of the codes. With it, nanos also do the second step."
                saved={keepsCodes}
                required={false}
                maxLength={2000}
                onChange={(key) => setData('code_key', key)}
            />
            {login?.has_code_key && !isMoved && (
                <SwitchField
                    label="Forget the key for codes"
                    hint="Then you enter the codes yourself."
                    checked={data.without_codes}
                    onChange={(forget) => setData('without_codes', forget)}
                />
            )}
            <fieldset className="space-y-2">
                <legend className="mb-2 text-body font-medium">Who may use it</legend>
                <NanoChoice
                    access={{ all_nanos: data.all_nanos, nano_ids: data.nano_ids }}
                    onChange={(access) => setData({ ...data, ...access })}
                />
            </fieldset>
            <SwitchField
                label="Ask me each time"
                hint="You say yes before a nano signs in with it, in every mode. A routine can’t wait long for that."
                checked={data.asks}
                onChange={(asks) => setData('asks', asks)}
            />
            <Problem text={offline} />
            <DialogFooter>
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
            </DialogFooter>
        </form>
    );
}
