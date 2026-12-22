import { Form, Link } from '@inertiajs/react';

import AuthLayout from '@/components/AuthLayout';
import Field, { buttonClass, inputClass } from '@/components/Field';

export default function Login({ can_register }: { can_register: boolean }) {
    return (
        <AuthLayout title="Log in to Nanocrew">
            <Form action="/login" method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        <Field label="Email" error={errors.email}>
                            {(id) => (
                                <input
                                    id={id}
                                    name="email"
                                    type="email"
                                    autoComplete="email"
                                    required
                                    className={inputClass}
                                />
                            )}
                        </Field>
                        <Field label="Password" error={errors.password}>
                            {(id) => (
                                <input
                                    id={id}
                                    name="password"
                                    type="password"
                                    autoComplete="current-password"
                                    required
                                    className={inputClass}
                                />
                            )}
                        </Field>
                        <button type="submit" disabled={processing} className={`${buttonClass} w-full`}>
                            Log in
                        </button>
                    </>
                )}
            </Form>
            {can_register && (
                <p className="text-muted">
                    First time here?{' '}
                    <Link href="/register" className="font-medium text-ink underline underline-offset-4">
                        Create your account
                    </Link>
                </p>
            )}
        </AuthLayout>
    );
}
