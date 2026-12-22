import { Form, Link } from '@inertiajs/react';

import AuthPage from '@/components/AuthPage';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';

export default function Register() {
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
