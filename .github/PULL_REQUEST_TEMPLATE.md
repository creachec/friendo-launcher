## Resumo

<!-- Descreva em 2–4 linhas o problema resolvido ou a melhoria entregue. -->

@coderabbitai summary

## O que mudou

- 

## Verificação

- [ ] `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1` verde (`tsc`, Vitest, `vite build`, `cargo test`)
- [ ] Testado sem vazamento de segredos, chaves privadas ou caminhos locais pessoais
- [ ] Se mexeu em UI: verificado com controle (10-foot), tema claro (**Cristal**) e isolamento de backdrop
- [ ] Se mexeu em Rust/IPC: comando registrado em `generate_handler!` e espelhado em `src/api/tauri.ts`

## Contexto / Referências

- Cartão / Issue / ADR (opcional): 
