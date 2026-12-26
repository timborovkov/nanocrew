import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';

/** Stands where the one that's saved would be. It says nothing about how long that is. */
const DOTS = '•'.repeat(16);

interface SecretProps {
    label: string;
    value: string;
    error?: string;
    hint?: string;
    required?: boolean;
    /** Whether there is one already. It never comes back here, so this is how people know. */
    saved?: boolean;
    placeholder?: string;
    maxLength?: number;
    onChange: (value: string) => void;
}

/** A key, token or password that's kept. Left empty where it isn't required, the saved one stays. */
export function SecretField({
    label,
    value,
    error,
    hint,
    required = true,
    saved = false,
    placeholder,
    maxLength = 8000,
    onChange,
}: SecretProps) {
    const stays = saved && !required;

    return (
        <Field
            label={label}
            hint={stays ? 'To replace it, enter a new one.' : hint}
            error={error}
            saved={saved}
        >
            {(control) => (
                <Input
                    {...control}
                    type="password"
                    value={value}
                    autoComplete="off"
                    spellCheck={false}
                    placeholder={stays ? DOTS : placeholder}
                    maxLength={maxLength}
                    required={required}
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}

interface ClientProps {
    clientId: string;
    clientSecret: string;
    redirectAddress: string;
    error?: string;
    secretError?: string;
    onClientId: (value: string) => void;
    onClientSecret: (value: string) => void;
}

/** For servers that only let in apps someone made there by hand. */
export function ClientFields(props: ClientProps) {
    return (
        <div className="space-y-4 rounded-xl border p-4">
            <p className="text-body-sm text-muted-foreground">
                Create an app at the server, and give it this redirect address:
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
