import Field from '@/components/Field';
import { Input } from '@/components/ui/input';

/** What someone fills in for a new account. */
export default function AccountFields({ errors }: { errors: Record<string, string> }) {
    return (
        <>
            <Field label="Name" error={errors.name}>
                {(control) => (
                    <Input {...control} name="name" size="lg" autoComplete="name" required />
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
        </>
    );
}
