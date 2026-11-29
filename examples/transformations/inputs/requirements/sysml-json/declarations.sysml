package <M> Mechanics {
    part def <F> 'Fuel Pump';
    part <P> pumps : 'Fuel Pump'[4];
    part <B> backups :> pumps;
    part def <H> Housing { part builtIn : 'Fuel Pump'; }
    part <A> assembly : Housing { part :>> builtIn; }
    requirement def <X> Pressure;
    requirement def <Y> Flow;
    requirement def <Z> Rated :> Pressure, Flow;
}
