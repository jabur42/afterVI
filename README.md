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

## Onde está (2026-11-27)

**13,8 fps de média na cutscene de abertura, com o jogo instalado num HD
mecânico.** Antes deste fork eram 11,1 fps.

Medido na cutscene de abertura (o carro da Lucia), no primeiro minuto depois que
ela começa. A máquina:

- Windows 11
- Ryzen 7 3700X
- RTX 2070 8 GB, sem Resizable BAR
- 24 GB de RAM
- Jogo num HD SATA de 1 TB (Seagate ST1000DM010, 7200 rpm)
- Cache de blocos num NVMe de 250 GB

Ray tracing desligado. Os números variam 1 a 2 fps de uma execução para outra,
então só conta como ganho o que se repete.

| Execução | O que mudou | Média na cutscene |
|---|---|---|
| base | perfil Series S, escala de render 0,5 | 11,1 fps |
| + `VICTORY_BVH_MISS=1` | estruturas de ray tracing não percorridas | 11,8 fps |
| + `VICTORY_DSTORAGE_IO=one` | um handle por arquivo no streaming | 13,5 fps |
| + cache de blocos no NVMe | as leituras do HD passam a sair de um SSD | 14,0 fps (1ª vez) |
| + saída 720p + cortes de memória | `VICTORY_OUTPUT=1280x720`, `VICTORY_RESIDENCY=1`, `VICTORY_KEEP_FREED=0` | 11,6 a 12,2 fps |
| + ports 6 e 7 do renderer, descarte e pouso em threads próprias, correção da pele | `VICTORY_PORT_GUARD=1`, `VICTORY_PORT_JOURNAL=1`, `VICTORY_BURY_ASIDE=1`, `VICTORY_LAND_ASIDE=1` | **13,8 fps** (execução 24) |

O HD não é mais o gargalo. O jogo fica todo no disco mecânico, e o cache de
blocos (`VICTORY_DSTORAGE_CACHE`) guarda num SSD pequeno só o que já foi lido,
até 16 GB. Na primeira vez que uma cena carrega, ela ainda depende do HD.
Depois disso, sai do cache.

A cutscene ainda cai para 3 a 5 fps durante uns 5 segundos, quando a primeira
cena carrega.

### O que segura o frame agora: a placa

Um trace do frame na cutscene (`VICTORY_TIMELINE`, execução 30) mostrou a RTX
2070 trabalhando ~67 ms por frame, parada só ~18 ms. Com a placa nesse ritmo, o
teto fica entre 15 e 20 fps, por mais que a CPU melhore.

Com `VICTORY_GPU_TIMING` (execução 32), esses ~67 ms se dividem assim:

| Parte | Tempo por frame |
|---|---|
| Comandos do próprio jogo: dispatches, indirect, mesh shaders, cópias | ~48 ms |
| Trabalho nosso: envio das texturas que o jogo escreveu, comparações por hash das cópias, barreiras | ~20 ms |

Nenhum shader isolado pesa: o comando mais caro leva 1,9 ms, e os seguintes
levam ~0,9 ms cada. Baixar a escala de render de 0,5 para 0,33 não ajudou
(12,1 fps na execução 33). O custo, portanto, não vem da resolução.

Os outros limites, menores agora:

- **CPU preparando o frame:** ~50 ms na thread de envio, em paralelo com a
  placa. A devolução do que os shaders escreveram já roda numa thread própria
  (o relay, ligado por padrão).
- **RAM:** pico de 21 GB nos 24 GB da máquina, com 0,3 a 1,9 GB livres. Funciona,
  mas sem folga.

### Testado nesta placa, sem ganho

Comparados com o A/B dentro da mesma execução (`VICTORY_AB`, só no build
`diag`), cada um repetido com a ordem trocada:

- `VICTORY_FILL_TITLE=2`: +1,4 a +2,4 ms
- `VICTORY_PLACED_ORDER=1`: -6 ms numa execução e +12 ms na outra, com a ordem
  trocada. Era viés de posição.
- 6 workers de pipeline: +0,5 ms
- `VICTORY_PIPELINE_WAIT_MS=150`: +7,3 ms
- `VICTORY_TEXTURE_STAGE_MB=512`: -3,7 ms numa execução e +0,4 ms na outra
- `VICTORY_MERGE_SUBMISSIONS`, portado do fork do Peppa: +5,3 ms. Baixa os envios
  de 14 para 10 por frame, mas a placa paga por lista (~325 por frame), não por
  envio. O port não está neste branch.
- Escala de render 0,33: 12,1 fps, contra 13,8 com 0,5

Esses switches ganharam numa RTX 5080, onde o limite é a CPU. Aqui o limite é a
placa.

### Bugs visuais

- A pele dos personagens tinha manchas pretas. A correção do cool_fox (texturas
  de pele e decoração assadas só quando os bytes chegam) resolveu isso na
  execução 24.
- Vistos antes e ainda não reconferidos:
  - cabelos virando uma massa ruidosa
  - rostos pretos em algumas tomadas
  - a roupa da Lucia mudando entre tomadas
  - cenas quase pretas por um instante
  - mãos fantasmas do upscaler a meia resolução

## O que este fork acrescenta

| Mudança | Onde | O que faz |
|---|---|---|
| Cache de blocos do streaming | `crates/victory-hle/src/modules/dstorage.rs` | Com `VICTORY_DSTORAGE_CACHE=<pasta>`, guarda os arquivos do jogo numa pasta (ponha num SSD), em blocos de 256 KiB. Leituras próximas dividem um seek do HD, e as seguintes saem do cache. `VICTORY_DSTORAGE_CACHE_GB` limita o tamanho (16 por padrão). O cache sobrevive entre builds. Tem teste. |
| `VICTORY_WAIT_RESIDENT=textures` | `crates/victory-gpu/src/host.rs` | Espera a residência só das texturas. Os buffers seguem na hora (issue #346 do Belobug). |
| Buffers de `shadow::exact` fora do lock | `crates/victory-gpu/src/shadow.rs` | São criados de 50 a 70 buffers por frame. Antes, cada um bloqueava todas as outras consultas. |
| `VICTORY_BVH_MISS=1` | `crates/victory-shader/src/emit/intersect.rs` | Sem o construtor de estruturas, todo teste de nó erra na hora, em vez de percorrer memória que nunca foi construída (~10 ms por frame). Ideia de trustno1-coder/VIctory-NVIDIA 24a479d3. Entra na chave do cache de shaders. |
| `VICTORY_BURY_ASIDE=1` | `crates/victory-gpu/src/host.rs` | Objetos que só esperavam a placa são liberados numa thread própria. Peppa 92b7cf9, via fxceless #1224. |
| `VICTORY_LAND_ASIDE=1` | `crates/victory-gpu/src/host.rs` | O pouso roda ao lado da thread de envio, não dentro dela (fxceless #1146). |
| `VICTORY_SKIP_WC_BACK`, `_KEEP`, `_COMPARE` | `crates/victory-gpu/src/census.rs` | Experimento: não devolve as cópias de memória write-combining que a CPU do jogo só escreve. `_KEEP=<bytes>` ainda devolve as escritas pequenas (Peppa ca2432b). Desligado por padrão. |
| `VICTORY_CENSUS=1` | `crates/victory-gpu/src/census.rs` | Só registra no log, a cada 10 s, quais buffers do jogo têm cópia na placa e quanto vai e volta por frame. |
| Correção das texturas assadas (cool_fox) | `crates/victory-gpu/src/draw.rs`, `descriptor/host.rs` | O jogo assa pele e decorações em texturas próprias enquanto carrega. Antes, o que ainda não tinha chegado à placa era assado como nada. |
| Ganchos de A/B | `draw.rs`, `pipeline/make.rs` | No build `diag`, `VICTORY_AB` pode ligar e desligar `VICTORY_PIPELINE_WORKERS_6`, `VICTORY_PIPELINE_WAIT_150` e `VICTORY_TEXTURE_STAGE_512` durante a execução. |
| `-Console` no `play.ps1` | `scripts/play.ps1` | `-Console series-s` passa o perfil do console para `victory run`. |

## Como rodar (a receita da execução 24)

Você precisa de:

- Windows 10/11 x64
- CPU com AVX2
- GPU Direct3D 12 com shader model 6.6 e mesh shaders
- Rust (a toolchain é fixada)
- As build tools do MSVC
- O seu próprio dump do título

```powershell
git clone https://github.com/jabur42/afterVI
cd afterVI
copy victory.example.toml victory.toml      # ajuste os caminhos, fora desta pasta
cargo build --locked --release -p victory
```

Antes da primeira execução, rode os dois comandos abaixo. Os dois podem ser
interrompidos e retomados.

```powershell
$env:VICTORY_BVH_MISS='1'; $env:VICTORY_D3D12_ADAPTER='NVIDIA'
target\release\victory.exe shaders           # traduz todos os shaders (leva minutos)
target\release\victory.exe warm --used       # pipelines das execuções anteriores
```

Refaça os dois depois de qualquer mudança no tradutor de shaders.

Para jogar, troque `<...>` pelos seus caminhos. O executável pode ficar num HD.
A pasta do cache deve ficar num SSD.

```powershell
scripts\play.ps1 -Exe <executável da sua cópia> -Build release -Console series-s -More @{
  VICTORY_OUTPUT='1280x720'; VICTORY_RENDER_SCALE='0.5'; VICTORY_UPSCALER='6'
  VICTORY_RESIDENCY='1'; VICTORY_KEEP_FREED='0'
  VICTORY_D3D12_ADAPTER='NVIDIA'; VICTORY_FALLBACK_HEAPS='1'; VICTORY_PIPELINE_BOOK='1'
  VICTORY_PIPELINE_WAIT_MS='100'; VICTORY_CARD_BUFFERS_MIN_KB='64'; VICTORY_CARD_BUFFERS_MB='1536'
  VICTORY_WAIT_RESIDENT='textures'; VICTORY_BVH_MISS='1'
  VICTORY_DSTORAGE_IO='one'; VICTORY_DSTORAGE_CACHE='<pasta num SSD>'
  VICTORY_LAND_THREADS='8'; VICTORY_MAP_THREADS='auto'
  VICTORY_BURY_ASIDE='1'; VICTORY_LAND_ASIDE='1'
  VICTORY_PORT_GUARD='1'; VICTORY_PORT_JOURNAL='1'
}
```

Observações:

- `VICTORY_UPSCALER='6'` (o upscaler do próprio jogo) é necessário a 720p. Com
  o FidelityFX do perfil Series S, 720p trava uns 49 s depois de abrir: o FSR
  recusa o tamanho e o jogo divide por zero.
- O cache de blocos cresce até `VICTORY_DSTORAGE_CACHE_GB` (16 GB) na primeira
  vez que as cenas carregam. Apague a pasta para liberar o espaço.
- `VICTORY_DSTORAGE_LOG=<arquivo.tsv>` grava cada leitura do streaming. Uma vez
  por segundo, grava também o custo do mapeamento de páginas (linhas `M`).
- O resto (comandos, switches, ray tracing, FSR 4) está no
  [README do Belobug](https://github.com/Belobug/VIctory-Belobug-AMD#readme) e em
  [docs/README-fxceless.md](docs/README-fxceless.md). Cada switch `VICTORY_...`
  é descrito num comentário no lugar do código onde é lido.

## O que estamos fazendo e o que falta

A meta são 25 a 30 fps, o que pede ~35 ms de placa por frame. Hoje são ~67 ms.

**Em andamento:**

1. **Cortar os ~20 ms que são nossos na placa.** Primeiro um A/B no build
   `diag` mede quanto custam os preludes (`list.prelude`, em `host.rs`: ~14 ms
   em 67 listas, quase tudo reenvio de texturas escritas pelo jogo; as cópias
   duplas de depth são só 0 a 11 por frame) e as comparações por hash
   (`card_before`, ~12 ms em 37 listas). Depois, cortar a maior das duas.
2. **Shaders do jogo traduzidos (~48 ms).** O fxceless mediu que eles têm ~2,4
   vezes as instruções do original de console. É o maior potencial e o trabalho
   mais incerto.

**Depois:**

3. **Limites de lista.** São ~325 listas por frame. O Kelvaroq voltou a usar uma
   lista por lista do jogo e diz ter chegado a 22 ms de placa com uma camada de
   memória nova, que ainda não foi publicada.
4. **Memória.** Descobrir o que enche os 21 GB. No build `diag`
   (`--profile diag --features diagnostics`) aparecem as linhas de memória por
   categoria.
5. **Draws descartados.** De 100 a 800 por frame ficavam sem pipeline no host.
   É o principal suspeito pelos cabelos errados. Não foi reconferido depois dos
   últimos ports.
6. **Publicar os números da RTX 2070** e abrir um PR para o Belobug.

## Créditos

Todo o histórico dos forks anteriores foi mantido. Este fork só soma os commits
`afterVI: ...` no topo.

- **[VIctory](https://github.com/Marvisak/VIctory)**, de Marvisak e
  contribuidores: o loader, os serviços de runtime, o back end Direct3D 12 e o
  recompilador de shaders.
- **[Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD)**
  e todos os forks e contribuidores listados no README dele: a base inteira deste.
- **[trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)**:
  a ideia do `VICTORY_BVH_MISS`.
- **codec-d/cool_fox**: os cortes de memória (`VICTORY_RESIDENCY`), já presentes
  na base, e a correção das texturas assadas.
- **[Peppacodes/playablegames-peppa](https://github.com/Peppacodes/playablegames-peppa)**:
  `VICTORY_BURY_ASIDE`, `VICTORY_SKIP_WC_KEEP` e as medições de A/B.
- **fxceless/victory-fork** e quem contribuiu lá: `VICTORY_LAND_ASIDE`, e a
  medição das instruções dos shaders.
- As mudanças deste fork foram feitas com [Claude Code](https://claude.com/claude-code).

## Licença

GPL-3.0-or-later, como o VIctory. Veja [LICENSE](LICENSE). O único arquivo fora
dela está em [docs/asset-policy.md](docs/asset-policy.md).
