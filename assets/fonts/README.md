# Inter

界面用的拉丁字体，从 [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1)（SIL Open Font License 1.1，
见同目录 `OFL.txt`）里裁剪而来：只保留拉丁字母、数字和常用符号，两个文件合计约 280 KB。
中文等文字不在里面，由操作系统字体补齐（macOS：苹方；Windows：微软雅黑）。

重新生成（需要 [fontTools](https://fonttools.readthedocs.io)）：

```bash
U="U+0020-007E,U+00A0-00FF,U+0100-017F,U+2000-206F,U+20A0-20CF,U+2122,U+2190-21FF,U+2212,U+2215,U+221E,U+25A0-25FF,U+2600-26FF,U+2700-27BF"
for w in Regular SemiBold; do
  pyftsubset "extras/ttf/Inter-$w.ttf" --unicodes="$U" --layout-features='*' --output-file="assets/fonts/Inter-$w.ttf"
done
```
