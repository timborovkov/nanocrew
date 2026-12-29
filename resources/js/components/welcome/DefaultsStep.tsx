import ModelJobs from '@/components/models/ModelJobs';
import WelcomeStep from '@/components/welcome/WelcomeStep';
import type { WelcomeProps } from '@/lib/setup';

/** Shows which model does what, already filled in from what they connected. */
export default function DefaultsStep(props: WelcomeProps) {
    const { step, steps, connections, pictureModel } = props;

    return (
        <WelcomeStep
            step={step}
            steps={steps}
            title="What your models do"
            about={
                <p>
                    These are set from what you connected, so you can just go on. Change any of them
                    here, or later in Settings.
                </p>
            }
            done
        >
            <ModelJobs connections={connections} pictureModel={pictureModel} picks />
        </WelcomeStep>
    );
}
