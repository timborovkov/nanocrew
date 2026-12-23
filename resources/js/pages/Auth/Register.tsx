import { Form, Link } from '@inertiajs/react';

import AuthPage from '@/components/AuthPage';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';

type Props = { needs_code: boolean; lacks_code: boolean };

export default function Register({ needs_code, lacks_code }: Props) {
    if (lacks_code) {
        return <CodeMissing />;
    }

    return (
        <AuthPage title="Create your account">
            <Form action="/register" method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        <Field label="Name" error={errors.name}>
                            {(control) => (
                                <Input
                                    {...control}
                                    name="name"
                                    size="lg"
                                    autoComplete="name"
                                    required
                                />
                            )}
                        </Field>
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
                                    autoComplete="new-password"
                                    required
                                />
                            )}
                        </Field>
                        <Field label="Password again">
                            {(control) => (
                                <Input
                                    {...control}
                                    name="password_confirmation"
                                    type="password"
                                    size="lg"
                                    autoComplete="new-password"
                                    required
                                />
                            )}
                        </Field>
                        {needs_code && (
                            <Field
                                label="Sign-up code"
                                hint="The server’s SIGN_UP_CODE setting."
                                error={errors.code}
                            >
                                {(control) => (
                                    <Input
                                        {...control}
                                        name="code"
                                        size="lg"
                                        autoComplete="off"
                                        required
                                    />
                                )}
                            </Field>
                        )}
                        <Button type="submit" size="lg" disabled={processing} className="w-full">
                            Create account
                        </Button>
                    </>
                )}
            </Form>
            <p className="text-body text-muted-foreground">
                Already signed up?{' '}
                <Link href="/login" className="text-foreground underline underline-offset-4">
                    Log in
                </Link>
            </p>
        </AuthPage>
    );
}

/** Whoever signs up first owns the install, so a public one can't be claimed without a code. */
function CodeMissing() {
    return (
        <AuthPage title="Set a sign-up code first">
            <div className="space-y-4 text-body">
                <p>
                    The first account owns this Nanocrew. So that no stranger gets it, set{' '}
                    <Code>SIGN_UP_CODE</Code> on the server to something long that only you know.
                </p>
                <ul className="list-disc space-y-4 pl-5">
                    <li>
                        With Docker Compose, add it to the file <Code>.env</Code> beside{' '}
                        <Code>compose.yaml</Code>. Then run{' '}
                        <Code>docker compose up --detach --wait</Code> there.
                    </li>
                    <li>On Railway, add it to the service’s variables, and deploy the change.</li>
                </ul>
                <p>Then open this page again, and sign up with the code.</p>
            </div>
        </AuthPage>
    );
}

function Code({ children }: { children: string }) {
    return <code className="font-mono wrap-anywhere">{children}</code>;
}
