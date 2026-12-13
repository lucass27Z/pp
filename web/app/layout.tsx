import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Notas",
  description: "Notas e capturas de tela",
};

export default function RootLayout({
  children,
}: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="pt-BR">
      <body>{children}</body>
    </html>
  );
}
