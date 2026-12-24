import { Form, Link, usePage } from '@inertiajs/react';

import AuthPage from '@/components/AuthPage';
import Field from '@/components/Field';
import PasskeyLogin from '@/components/login/PasskeyLogin';
import SsoLogin from '@/components/login/SsoLogin';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { passkeySupport } from '@/lib/passkeys';
import type { SsoOffer } from '@/lib/types';

interface Props {
    can_register: boolean;
    /** The server's address, if passkeys can work there. */
    passkey_origin: string | null;
    sso: SsoOffer | null;
}

export default function Login({ can_register, passkey_origin, sso }: Props) {
    const { problem } = usePage().flash;

    return (
        <AuthPage title="Log in" tab="Log in to Nanocrew">
            {typeof problem === 'string' && <Problem text={problem} className="text-body" />}
            {sso?.required && (
                <>
                    <SsoLogin label={`Log in with ${sso.name}`} variant="default" />
                    <div className="space-y-1 border-t pt-8">
                        <h2 className="text-heading3 font-medium">Not connected yet?</h2>
                        <p className="text-body wrap-anywhere text-muted-foreground">
                            If you have an account here with a password, enter it once and then log
                            in with {sso.name}. After that you only need {sso.name}.
                        </p>
                    </div>
                </>
            )}
            <Form action="/login" method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        <Field label="Email" error={errors.email ?? errors.sso}>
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
                        <Button
                            type="submit"
                            variant={sso?.required ? 'secondary' : 'default'}
                            size="lg"
                            disabled={processing}
                            className="w-full"
                        >
                            {sso?.required ? 'Connect my account' : 'Log in'}
                        </Button>
                    </>
                )}
            </Form>
            {(passkeySupport(passkey_origin) === 'ready' || (sso && !sso.required)) && (
                <div className="space-y-3">
                    {sso && !sso.required && <SsoLogin label={`Log in with ${sso.name}`} />}
                    {passkeySupport(passkey_origin) === 'ready' && <PasskeyLogin />}
                </div>
            )}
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
