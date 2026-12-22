import CopyButton from '@/components/chat/CopyButton';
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
        <div className="space-y-4 rounded-lg bg-muted p-4">
            <div className="text-body-sm text-muted-foreground">
                Create an app at the server, and give it this redirect address:
                <div className="mt-1 flex items-center gap-2">
                    <code className="min-w-0 font-mono break-all text-foreground select-all">
                        {props.redirectAddress}
                    </code>
                    <CopyButton label="Copy redirect address" read={() => props.redirectAddress} />
                </div>
            </div>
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
