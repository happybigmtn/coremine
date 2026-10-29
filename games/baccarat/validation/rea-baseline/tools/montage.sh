#!/bin/bash
# montage.sh OUT.png COLS W FILES... -- tile stills (scaled to width W) with their file names as captions
out=$1; cols=$2; w=$3; shift 3
n=$#; rows=$(( (n + cols - 1) / cols ))
args=(); i=0; filt=""
for f in "$@"; do args+=(-i "$f"); lab=$(basename "$f" .png); filt+="[$i:v]scale=$w:-2,drawtext=text='$lab':x=6:y=6:fontsize=18:fontcolor=yellow:box=1:boxcolor=black@0.6[v$i];"; i=$((i+1)); done
in=""; for j in $(seq 0 $((n-1))); do in+="[v$j]"; done
ffmpeg -v error -y "${args[@]}" -filter_complex "${filt}${in}xstack=inputs=$n:layout=$(python3 -c "
c=$cols;n=$n
print('|'.join(f'{\"+\".join([\"w0\"]*(k%c)) or 0}_{\"+\".join([\"h0\"]*(k//c)) or 0}' for k in range(n)))"):fill=black" "$out"
