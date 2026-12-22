import { Form, Link } from '@inertiajs/react';

import AuthLayout from '@/components/AuthLayout';
import Field, { buttonClass, inputClass } from '@/components/Field';

export default function Register() {
    return (
        <AuthLayout title="Create your account">
            <Form action="/register" method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        <Field label="Name" error={errors.name}>
                            {(id) => <input id={id} name="name" autoComplete="name" required className={inputClass} />}
                        </Field>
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
                                    autoComplete="new-password"
                                    required
                                    className={inputClass}
                                />
                            )}
                        </Field>
                        <Field label="Password again">
                            {(id) => (
                                <input
                                    id={id}
                                    name="password_confirmation"
                                    type="password"
                                    autoComplete="new-password"
                                    required
                                    className={inputClass}
                                />
                            )}
                        </Field>
                        <button type="submit" disabled={processing} className={`${buttonClass} w-full`}>
                            Create account
                        </button>
                    </>
                )}
            </Form>
            <p className="text-muted">
                Already signed up?{' '}
                <Link href="/login" className="font-medium text-ink underline underline-offset-4">
                    Log in
                </Link>
            </p>
        </AuthLayout>
    );
}
