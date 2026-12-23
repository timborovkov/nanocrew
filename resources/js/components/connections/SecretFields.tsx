import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';

interface SecretProps {
    label: string;
    value: string;
    error?: string;
    hint?: string;
    required?: boolean;
    onChange: (value: string) => void;
}

export function SecretField({ label, value, error, hint, required = true, onChange }: SecretProps) {
    return (
        <Field label={label} hint={hint} error={error}>
            {(control) => (
                <Input
                    {...control}
                    type="password"
                    value={value}
                    autoComplete="off"
                    spellCheck={false}
                    maxLength={8000}
                    required={required}
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}

interface ClientProps {
    /** How to make an app at a service that needs one. */
    guide?: { name: string; address: string };

    clientId: string;
    clientSecret: string;
    redirectAddress: string;
    error?: string;
    secretError?: string;
    onClientId: (value: string) => void;
    onClientSecret: (value: string) => void;
}

/** For servers that only let in apps someone made there by hand. */
export function ClientFields({ guide, ...props }: ClientProps) {
    return (
        <div className="space-y-4 rounded-xl border p-4">
            <p className="text-body-sm text-muted-foreground">
                {guide ? (
                    <>
                        {guide.name} only lets in apps that someone made there. Make one for
                        yourself as in{' '}
                        <a
                            href={guide.address}
                            target="_blank"
                            rel="noreferrer"
                            className="text-link hover:underline"
                        >
                            {guide.name}’s guide
                        </a>
                        , and give it this redirect address:
                    </>
                ) : (
                    'Create an app at the server, and give it this redirect address:'
                )}
            </p>
            <CopyLine label="Redirect address" text={props.redirectAddress} />
            <Field label="Client ID" error={props.error}>
                {(control) => (
                    <Input
                        {...control}
                        value={props.clientId}
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={2000}
                        required
                        onChange={(event) => props.onClientId(event.target.value)}
                    />
                )}
            </Field>
            <SecretField
                label="Client secret (if it has one)"
                value={props.clientSecret}
                error={props.secretError}
                required={false}
                onChange={props.onClientSecret}
            />
        </div>
    );
}
