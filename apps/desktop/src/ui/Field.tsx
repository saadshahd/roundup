import "./Field.css";
import type { JSX } from "@solidjs/web";
import { Field as FieldRoot, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/solid/field";
import { Input as TextInput } from "@ui-sdk/solid/input";
import { Textarea as TextArea } from "@ui-sdk/solid/textarea";

type Text<P extends { value?: unknown; onValueChange?: unknown }> = (P & { value?: undefined }) | (P & { value: NonNullable<P["value"]>; onValueChange: NonNullable<P["onValueChange"]> });

const Input: (props: Text<Parameters<typeof TextInput>[0]>) => JSX.Element = TextInput;

const Textarea: (props: Text<Parameters<typeof TextArea>[0]>) => JSX.Element = TextArea;

export const Field = { Root: FieldRoot, Label: FieldLabel, Input, Textarea, HelperText: FieldDescription, ErrorText: FieldError };
