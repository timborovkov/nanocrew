import { Form, Link } from '@inertiajs/react';

import AuthPage from '@/components/AuthPage';
import Field from '@/components/Field';
import PasskeyLogin from '@/components/login/PasskeyLogin';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { passkeySupport } from '@/lib/passkeys';

interface Props {
    can_register: boolean;
    /** The server's address, if passkeys can work there. */
    passkey_origin: string | null;
}

export default function Login({ can_register, passkey_origin }: Props) {
    return (
        <AuthPage title="Log in" tab="Log in to Nanocrew">
            <Form action="/login" method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        <Field label="Email" error={errors.email}>
                            {(control) => (
                                <Input
                                    {...control}
                                    name="email"
                                    type="email"
                                    size="lg"
                                    autoComplete="email"
                                    required
                                />
                            )}
                        </Field>
                        <Field label="Password" error={errors.password}>
                            {(control) => (
                                <Input
                                    {...control}
                                    name="password"
                                    type="password"
                                    size="lg"
                                    autoComplete="current-password"
                                    required
                                />
                            )}
                        </Field>
                        <Button type="submit" size="lg" disabled={processing} className="w-full">
                            Log in
                        </Button>
                    </>
                )}
            </Form>
            {passkeySupport(passkey_origin) === 'ready' && <PasskeyLogin />}
            {can_register && (
                <p className="text-body text-muted-foreground">
                    First time here?{' '}
                    <Link href="/register" className="text-foreground underline underline-offset-4">
                        Create your account
                    </Link>
                </p>
            )}
        </AuthPage>
    );
}
