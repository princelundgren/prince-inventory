/** The app's logo, beside or above its name, which is what a screen reader says. */
export function Logo({ size }: { size: number }) {
  return <img src={`${import.meta.env.BASE_URL}logo.svg`} alt="" width={size} height={size} />;
}
