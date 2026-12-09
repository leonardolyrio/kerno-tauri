<p align="center">
  <img src="logo.svg" alt="Kerno Logo" width="84" height="84" />
</p>

<h1 align="center">Kerno</h1>

<p align="center">
  Diagnóstico visual de hardware, saúde de discos (SMART) em grade estilo GitHub, limpeza segura com log, otimizações reversíveis e detector de Tela Azul (BSOD) para **Windows e Linux** — leve (~10 MB de RAM) e construído com <strong>Tauri v2 + Rust</strong>.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/Rust-Backend-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Linux-AppImage%20%7C%20deb%20%7C%20Arch-FCC624?style=flat-square&logo=linux&logoColor=black" alt="Linux" />
  <img src="https://img.shields.io/badge/License-MIT-146c43?style=flat-square" alt="MIT License" />
</p>

---

<!-- Coloque sua captura de tela em docs/screenshot.png para exibir aqui -->
![Kerno — Interface principal](docs/screenshot.png)

## Funcionalidades Principais

- **Telemetria em Tempo Real (`LIVE 2s`):** leitura assíncrona de uso e clock da CPU, memória RAM, modelo/uso/VRAM da GPU (`nvidia-smi` + `Win32_VideoController`), placa-mãe e BIOS sem travar a interface.
- **Discos & Mapa SMART estilo GitHub:** pareamento real entre cada partição (`C:\`, `D:\`, etc.) e seu disco físico (`Get-Partition | Get-Disk`), barra de espaço usado/livre e mapa visual proporcional de 416 blocos (`10×10 px`) com alternância entre **Saúde SMART**, **Ocupação** e **Temp / I/O**.
- **Limpeza Segura com Log:** calcula o tamanho real de pastas seguras (`%TEMP%`, `C:\Windows\Temp`, cache de shaders NVIDIA/DirectX, `npm-cache`, `pip`, `SoftwareDistribution\Download` e Lixeira), ignora arquivos em uso sem erro e registra tudo em um log detalhado.
- **Otimizações Básicas e Reversíveis:** lê o estado atual do Windows antes de aplicar qualquer mudança, oferecendo seletor de **Plano de Energia** (*Equilibrado*, *Alto Desempenho*, *Desempenho Máximo*) e switches seguros para **Hibernação (`hiberfil.sys`)**, **TRIM automático**, **GameDVR**, **Aceleração de Mouse** e **Transparência**.
- **Logs & Detector de Tela Azul (BSOD):** consulta `C:\Windows\Minidump` e eventos do Windows (`BugCheck 1001`, `Kernel-Power 41`, `disk`/`Ntfs`), traduzindo códigos hexadecimais (como `0x0000013a` e `0x00000116`) para linguagem clara com causa provável e ação recomendada.
- **Exportação para IA (`.md`) & Spec Card:** botão **Copiar p/ IA (.md)** no topo (e **Copiar Logs p/ IA** na aba de logs) que gera um prompt completo em Markdown pronto para colar em qualquer assistente de IA.
- **Elevação UAC em 1 clique:** botão **Abrir como Admin** para liberar leitura completa de sensores SMART e comandos administrativos do Windows.

---

## Arquitetura e Tecnologias

| Camada | Tecnologias | Papel |
|---|---|---|
| **Backend Nativo** | Rust, `tauri` v2, `sysinfo`, `serde` | Leitura assíncrona (`spawn_blocking`) de hardware, discos, limpeza, registro e logs |
| **Consultas Windows** | PowerShell CIM/WMI, `powercfg`, `fsutil`, `nvidia-smi` | Pareamento físico de discos, SMART, planos de energia e Event Viewer |
| **Frontend** | HTML5, Tailwind CSS, JavaScript (ES Modules), Lucide Icons | Interface técnica responsiva com atualização ao vivo a cada 2s |
| **Build & Distribuição** | Vite, `@tauri-apps/cli`, GitHub Actions | Empacotamento leve para `.exe` (NSIS) e `.msi` |

```mermaid
flowchart LR
    UI["Interface (WebView2)"] -->|"invoke() assíncrono"| Tauri["Tauri v2 Core"]
    Tauri -->|"spawn_blocking"| Rust["Módulos Rust"]
    Rust -->|"sysinfo"| HW["CPU / RAM / Discos"]
    Rust -->|"CIM / WMI / nvidia-smi"| SMART["SMART & GPU"]
    Rust -->|"fs / powercfg / fsutil"| Maint["Limpeza & Otimizações"]
    Rust -->|"Get-WinEvent"| Logs["BSOD & Event Viewer"]
```

---

## Comandos Internos (API Tauri)

- `scan_system` — Coleta CPU, memória RAM, sistema operacional, uptime e espaço das partições.
- `poll_live_metrics` — Atualiza uso/clock de CPU, RAM e GPU em segundo plano a cada 2 segundos.
- `scan_extended_telemetry` — Verifica status Admin, GPU, placa-mãe/BIOS, SMART físico e mapa partição ↔ disco.
- `scan_cleanup_targets` / `execute_cleanup` — Calcula e remove caches seguros retornando log detalhado.
- `get_optimizations_status` / `toggle_optimization` / `set_power_plan` — Lê e aplica ajustes seguros no Windows.
- `scan_system_logs` — Lê Minidumps e eventos críticos (`BugCheck`, `Kernel-Power 41`, `disk`/`Ntfs`).
- `relaunch_as_admin` — Relança o executável com elevação UAC.

---

## Requisitos

### Para quem vai apenas instalar e usar o `.exe`
- **Sistema Operacional:** Windows 10 (64-bit) ou Windows 11.
- **WebView2 Runtime:** já vem pré-instalado no Windows 11 e na maioria dos Windows 10 atualizados.
- **Permissões:** funciona como usuário padrão, mas recomenda-se clicar em **Abrir como Admin** dentro do app para leitura completa de temperaturas SMART, limpeza de `C:\Windows\Temp` e alteração de plano de energia/hibernação.

### Para quem vai compilar do código-fonte
- **Node.js** v18 ou superior
- **Rust** (`rustup` + `cargo`) — [rustup.rs](https://rustup.rs/)
- **Microsoft C++ Build Tools** (workload *Desenvolvimento para desktop com C++*)

---

## Como Usar

### Opção 1: Baixar o `.exe` pronto (Releases)
1. Acesse a aba **Releases** no repositório do GitHub.
2. Em **Assets**, baixe o instalador `Kerno_x.x.x_x64-setup.exe` (ou o `.msi` / `.zip`).
3. Execute o instalador e abra o **Kerno**.

### Opção 2: Rodar e compilar no VS Code

```bash
# 1. Clone o repositório
git clone https://github.com/leonardolyrio/kerno-tauri.git
cd kerno-tauri

# 2. Instale as dependências do frontend
npm install

# 3. Gere os ícones a partir da logo vetorial
npx tauri icon logo.svg

# 4. Rode em modo de desenvolvimento
npm run tauri dev
```

Para gerar o executável e o instalador `.exe` final:

```bash
npm run tauri build
```

Os arquivos compilados serão gerados em:
- **Executável portátil:** `src-tauri/target/release/kerno.exe`
- **Instalador Windows:** `src-tauri/target/release/bundle/nsis/Kerno_0.1.0_x64-setup.exe`

---

### Opção 3: Instalar nativamente no Arch Linux (`PKGBUILD`)

Para instalar o **Kerno** como programa nativo no menu de aplicativos e dock no Arch Linux (ou EndeavourOS/Manjaro) usando o `PKGBUILD` incluído na raiz:

```bash
git clone https://github.com/leonardolyrio/kerno-tauri.git
cd kerno-tauri
makepkg -si
```

---

## Publicando `.exe` nos Releases (Assets) do GitHub

Este repositório já inclui o workflow `.github/workflows/build-windows.yml`. Ao criar uma tag de versão, o GitHub compila automaticamente o `.exe` e o `.msi` em ambiente Windows e cria um rascunho na aba **Releases → Assets**:

```bash
git tag v0.1.0
git push origin v0.1.0
```

---

## Estrutura de Pastas

```text
kerno/
├── .github/workflows/
│   └── build-windows.yml      # Build automático do .exe/.msi no GitHub Actions
├── docs/                      # Capturas de tela (ex.: screenshot.png)
├── src/
│   └── main.js                # Lógica da interface, grade 416 blocos e polling 2s
├── src-tauri/
│   ├── capabilities/          # Permissões Tauri v2
│   ├── icons/                 # Ícones gerados via `npx tauri icon logo.svg`
│   ├── src/
│   │   ├── hardware.rs        # CPU, RAM, SO, discos e métricas ao vivo
│   │   ├── smart_windows.rs   # SMART físico, pareamento de partições, GPU e BIOS
│   │   ├── maintenance.rs     # Limpeza segura com log, plano de energia e UAC
│   │   ├── logs_windows.rs    # Leitor de Minidumps, BSOD e Event Viewer
│   │   ├── lib.rs             # Registro dos comandos Tauri
│   │   └── main.rs            # Ponto de entrada Windows
│   ├── Cargo.toml
│   └── tauri.conf.json
├── index.html                 # Estrutura visual e tokens de design
├── logo.svg                   # Logo vetorial oficial (K-Core)
├── package.json
├── vite.config.js
├── LICENSE
└── README.md
```

---

## Licença

Distribuído sob a licença **MIT**. Veja o arquivo [LICENSE](LICENSE) para mais detalhes.
