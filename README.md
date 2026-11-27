# afterVI

Um fork do [VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD),
que por sua vez vem do [VIctory](https://github.com/Marvisak/VIctory): uma camada
de compatibilidade que roda um título de Xbox Series nativamente no Windows, a
partir de arquivos que o próprio usuário fornece.

## O objetivo

**25 a 30 fps em um PC comum de 2019**: Ryzen 7 3700X, GeForce RTX 2070 (8 GB),
24 GB de RAM e o jogo num HD SATA. O Series S roda com hardware mais fraco; a
meta é chegar perto disso aqui.

O trabalho do Belobug e dos forks anteriores foi feito numa RX 7900 XTX com 64 GB
de RAM. Este fork mede o que muda num PC com metade da memória, uma placa NVIDIA
de 8 GB e um disco mecânico, e corrige o que trava ali.

**Este repositório não contém arquivos, código ou assets do jogo.** Você precisa
da sua própria cópia. O projeto não tem relação com a desenvolvedora nem com a
publicadora do jogo, nem é endossado por elas.

## Onde está (2026-11-26)

Medido na cutscene de abertura (o carro da Lucia), num Windows 11 com Ryzen 7
3700X, RTX 2070 8 GB (driver 621.24), 24 GB de RAM e o jogo num HD SATA. Ray
tracing desligado. Os números são a média dos segundos da cutscene abaixo de
29,5 fps (menus e telas de carregamento ficam em 30).

| Execução | O que mudou | Média na cutscene |
|---|---|---|
| base | perfil Series S, escala de render 0,5 | 11,1 fps |
| + `VICTORY_BVH_MISS=1` | estruturas de ray tracing não percorridas | 11,8 fps |
| + `VICTORY_DSTORAGE_IO=one` | um handle por arquivo no streaming | 13,5 fps |
| + cache de blocos no NVMe | leituras do HD saem de um SSD | 14,0 fps (1ª vez) |
| + saída 720p + cortes de memória | `VICTORY_OUTPUT=1280x720`, `VICTORY_RESIDENCY=1`, `VICTORY_KEEP_FREED=0` | **11,6 a 12,2 fps**, trechos em 13 a 16 |

A cutscene ainda cai para 3 a 5 fps durante uns 5 segundos, quando a primeira
cena carrega.

### O que segura o frame neste PC

1. **RAM.** Na cutscene o processo chega a 18-20 GB de memória privada e o
   sistema fica com menos de 1 GB livre. Sem os cortes de memória, o Windows
   pagina e o tempo de mapear páginas do título sobe de ~0,5 s para 1-1,7 s por
   segundo de jogo. Com 24 GB isso é o primeiro gargalo; 32 GB devem ajudar.
2. **CPU preparando o frame**, de 40 a 75 ms: cópias de buffers (15-25 ms),
   devolver o que os shaders escreveram (15-25 ms), sincronizar descritores
   (14-30 ms). A placa fica uns 23% ocupada; o resto do tempo ela espera.
3. **O lock do espaço de endereços** no mapeamento de páginas (`xmem`): picos
   de 400 a 900 ms de espera num segundo.
4. **Draws sem pipeline**: 100 a 800 por frame são descartados por não ter
   pipeline no host, mesmo sem nenhum sendo compilado. A causa ainda não foi
   achada. É o principal suspeito pelos cabelos e rostos errados.

O disco já não é o gargalo com o cache de blocos ligado.

### Bugs visuais vistos aqui

- Cabelos às vezes viram uma massa ruidosa ou um borrão de cor.
- Rostos ficam pretos em algumas tomadas (varia entre execuções).
- A roupa da Lucia muda entre tomadas (provável nível de detalhe menor no lugar
  do certo).
- Algumas cenas ficam quase todas pretas por um instante.
- Cópias fantasmas de mãos, provavelmente do upscaler a meia resolução.

## O que este fork acrescenta

| Mudança | Onde | O que faz |
|---|---|---|
| Cache de blocos do streaming | `crates/victory-hle/src/modules/dstorage.rs` | `VICTORY_DSTORAGE_CACHE=<pasta>` guarda os arquivos do jogo em blocos de 256 KiB numa pasta (ponha num SSD). Leituras próximas dividem um seek, e as seguintes saem do cache. `VICTORY_DSTORAGE_CACHE_GB` limita o tamanho (16 por padrão). Sobrevive entre builds. Tem teste. |
| `VICTORY_WAIT_RESIDENT=textures` | `crates/victory-gpu/src/host.rs` | Espera a residência só de texturas; buffers seguem na hora (issue #346 do Belobug). |
| Buffers de `shadow::exact` fora do lock | `crates/victory-gpu/src/shadow.rs` | 50 a 70 buffers são criados por frame; antes cada um bloqueava todas as outras consultas. |
| `VICTORY_BVH_MISS=1` | `crates/victory-shader/src/emit/intersect.rs` | Sem o construtor de estruturas, todo teste de nó erra na hora, em vez de percorrer memória que nunca foi construída (~10 ms por frame). Ideia de trustno1-coder/VIctory-NVIDIA 24a479d3. Entra na chave do cache de shaders. |
| `-Console` no `play.ps1` | `scripts/play.ps1` | `-Console series-s` passa o perfil do console para `victory run`. |

## Como rodar (a receita usada aqui)

Você precisa de Windows 10/11 x64, CPU com AVX2, GPU Direct3D 12 com shader model
6.6 e mesh shaders, Rust (a toolchain é fixada), as build tools do MSVC e o seu
próprio dump do título.

```powershell
git clone https://github.com/jabur42/afterVI
cd afterVI
copy victory.example.toml victory.toml      # ajuste os caminhos, fora desta pasta
cargo build --locked --release -p victory
```

Antes da primeira execução (os dois podem ser interrompidos e retomados):

```powershell
$env:VICTORY_BVH_MISS='1'; $env:VICTORY_D3D12_ADAPTER='NVIDIA'
target\release\victory.exe shaders           # todos os shaders traduzidos, minutos
target\release\victory.exe warm --used       # pipelines das execuções anteriores
```

Refaça os dois depois de qualquer mudança no tradutor de shaders.

Para jogar, troque `<...>` pelos seus caminhos:

```powershell
scripts\play.ps1 -Exe <executável da sua cópia> -Build release -Console series-s -More @{
  VICTORY_OUTPUT='1280x720'; VICTORY_RENDER_SCALE='0.5'; VICTORY_UPSCALER='6'
  VICTORY_RESIDENCY='1'; VICTORY_KEEP_FREED='0'
  VICTORY_D3D12_ADAPTER='NVIDIA'; VICTORY_FALLBACK_HEAPS='1'; VICTORY_PIPELINE_BOOK='1'
  VICTORY_PIPELINE_WAIT_MS='100'; VICTORY_CARD_BUFFERS_MIN_KB='64'; VICTORY_CARD_BUFFERS_MB='1536'
  VICTORY_WAIT_RESIDENT='textures'; VICTORY_BVH_MISS='1'
  VICTORY_DSTORAGE_IO='one'; VICTORY_DSTORAGE_CACHE='<pasta num SSD>'
}
```

Observações:

- `VICTORY_UPSCALER='6'` (o upscaler do próprio jogo) é necessário a 720p. Com
  o FidelityFX do perfil Series S, 720p trava uns 49 s depois de abrir: o FSR
  recusa o tamanho e o jogo divide por zero.
- O cache de blocos cresce até `VICTORY_DSTORAGE_CACHE_GB` (16 GB) na primeira
  vez que as cenas carregam. Apague a pasta para liberar o espaço.
- `VICTORY_DSTORAGE_LOG=<arquivo.tsv>` grava cada leitura do streaming e, uma
  vez por segundo, o custo do mapeamento de páginas (linhas `M`).
- O resto (comandos, switches, ray tracing, FSR 4) está no
  [README do Belobug](https://github.com/Belobug/VIctory-Belobug-AMD#readme) e em
  [docs/README-fxceless.md](docs/README-fxceless.md). Cada switch `VICTORY_...`
  é descrito num comentário onde é lido.

## Para quem quiser continuar

Próximos passos, do mais promissor para o menos:

1. **Memória**: descobrir o que enche os 18-20 GB na cutscene. O build `release`
   não tem o módulo de diagnóstico; com `--profile diag --features diagnostics`
   aparecem as linhas de memória por categoria.
2. **Draws descartados**: descobrir por que 100 a 800 draws por frame ficam sem
   pipeline. Dos 198 erros do `victory shaders`, 195 são geometry shaders que o
   jogo não usa (como diz o README do Belobug); os outros 3 ("uma máscara de
   lanes trocada onde nem toda lane roda") e as pipelines que o driver recusa
   são os próximos a olhar.
3. **Lock do mapeamento** (`crates/victory-hle/src/modules/xmem.rs`): testar
   valores de `VICTORY_MAP_THREADS` e `VICTORY_MAP_LEAN`.
4. **Devolver o que os shaders escreveram**: `VICTORY_LAND_THREADS=8` foi testado
   uma vez (12,2 fps contra 11,6 com 4), dentro da variação entre execuções.
5. `VICTORY_PORT_CONSTANTS=1` e os outros patches de renderer do Belobug, ainda
   não medidos nesta placa.
6. A GPU marca 99% de uso até na tela de título estática (4 draws por frame).
   Algo mantém a placa ocupada independente da cena.

## Créditos

Todo o histórico dos forks anteriores foi mantido. Este fork só soma o último
commit.

- **[VIctory](https://github.com/Marvisak/VIctory)**, de Marvisak e
  contribuidores: o loader, os serviços de runtime, o back end Direct3D 12 e o
  recompilador de shaders.
- **[Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD)**
  e todos os forks e contribuidores listados no README dele: a base inteira deste.
- **[trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)**:
  a ideia do `VICTORY_BVH_MISS`.
- **codec-d/cool_fox**: os cortes de memória (`VICTORY_RESIDENCY`), já presentes
  na base.
- As mudanças deste fork foram feitas com [Claude Code](https://claude.com/claude-code).

## Licença

GPL-3.0-or-later, como o VIctory. Veja [LICENSE](LICENSE). O único arquivo fora
dela está em [docs/asset-policy.md](docs/asset-policy.md).
