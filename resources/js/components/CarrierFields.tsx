import Choice from '@/components/Choice';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import OutLink from '@/components/messaging/OutLink';
import TextField from '@/components/messaging/TextField';
import { CARRIER_OPTIONS, CARRIERS, switchCarrier } from '@/lib/carriers';
import type { Carrier, CarrierAccount } from '@/lib/carriers';

interface Props {
    values: CarrierAccount;
    errors: Partial<Record<keyof CarrierAccount, string>>;
    use: 'calls' | 'texts';
    /** Whether there's a token for this account already. */
    saved: boolean;
    /** Whether it has to be entered again all the same. */
    needsToken: boolean;
    onChange: (changed: Partial<CarrierAccount>) => void;
}

/** A phone company, and what it takes to use a number there. */
export default function CarrierFields({ values, errors, use, saved, needsToken, onChange }: Props) {
    const about = CARRIERS[values.carrier];

    return (
        <>
            <Field label="Phone company" error={errors.carrier}>
                {(control) => (
                    <Choice<Carrier>
                        {...control}
                        options={CARRIER_OPTIONS}
                        value={values.carrier}
                        onChange={(carrier) => onChange(switchCarrier(carrier))}
                    />
                )}
            </Field>
            <p className="text-body-sm text-muted-foreground">
                What you need is at <OutLink to={about.console}>{about.name}</OutLink>. {about[use]}
            </p>
            {about.account && (
                <TextField
                    label={about.account.label}
                    hint={about.account.hint}
                    value={values.account}
                    error={errors.account}
                    onChange={(account) => onChange({ account })}
                />
            )}
            <SecretField
                label={about.token.label}
                hint={about.token.hint}
                saved={saved}
                required={needsToken}
                maxLength={200}
                value={values.token}
                error={errors.token}
                onChange={(token) => onChange({ token })}
            />
            {about.hasPublicKey && (
                <TextField
                    label="Public key"
                    hint="Beside the API keys, under Public Key. It shows this server what’s really from Telnyx."
                    value={values.public_key}
                    error={errors.public_key}
                    onChange={(key) => onChange({ public_key: key })}
                />
            )}
            <TextField
                label="Phone number"
                hint={`With a plus and its country, such as ${about.example}. ${
                    use === 'calls'
                        ? 'It has to be able to make calls, and it’s what people see.'
                        : 'It has to be able to send text messages.'
                }`}
                type="tel"
                value={values.number}
                error={errors.number}
                onChange={(number) => onChange({ number })}
            />
        </>
    );
}
